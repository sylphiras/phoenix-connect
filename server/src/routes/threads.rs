//! Threads, and posts in forum and media channels (which are threads too).

use super::channels::{target_for, visible_channel};
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type, ForumTag};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

const ARCHIVE_CHOICES: [u32; 4] = [60, 1440, 4320, 10080];
const MAX_TAGS_PER_POST: usize = 5;
const MAX_TAGS_PER_FORUM: usize = 20;

#[derive(Deserialize, Default)]
pub struct StarterMessage {
    #[serde(default)]
    content: String,
    #[serde(default)]
    attachment_ids: Vec<String>,
}

#[derive(Deserialize)]
pub struct CreateThread {
    name: String,
    /// 11 public (default) or 12 private. Forum and media posts are always public.
    #[serde(rename = "type")]
    kind: Option<u8>,
    auto_archive_minutes: Option<u32>,
    /// Start the thread from this message in the parent channel.
    message_id: Option<String>,
    /// The first message of a forum or media post.
    message: Option<StarterMessage>,
    #[serde(default)]
    applied_tags: Vec<String>,
}

fn clean_name(name: &str) -> ApiResult<String> {
    let n: String = name.trim().chars().take(100).collect();
    if n.is_empty() {
        return Err(ApiError::bad("Give it a title."));
    }
    Ok(n)
}

fn check_tags(
    parent: &models::Channel,
    wanted: &[String],
    parent_perms: u64,
) -> ApiResult<Vec<String>> {
    let tags = parent.available_tags.clone().unwrap_or_default();
    let mut out = Vec::new();
    for t in wanted {
        let Some(tag) = tags.iter().find(|x| &x.id == t) else {
            return Err(ApiError::bad("One of the tags doesn't exist anymore."));
        };
        if tag.moderated && parent_perms & (perms::MANAGE_THREADS | perms::ADMINISTRATOR) == 0 {
            return Err(ApiError::forbidden(format!(
                "Only moderators can use the \"{}\" tag.",
                tag.name
            )));
        }
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    if out.len() > MAX_TAGS_PER_POST {
        return Err(ApiError::bad(format!(
            "Up to {MAX_TAGS_PER_POST} tags per post."
        )));
    }
    Ok(out)
}

/// Make someone a member of a thread (they see it in their list and, if private, can see it at all).
pub async fn add_member(state: &AppState, thread_id: u64, user_id: u64) -> ApiResult<bool> {
    let n = sqlx::query("INSERT IGNORE INTO thread_members (channel_id, user_id) VALUES (?, ?)")
        .bind(thread_id)
        .bind(user_id)
        .execute(&state.db)
        .await?
        .rows_affected();
    Ok(n > 0)
}

/// Note activity in a thread: count the message, unarchive it, and add the author as a member.
pub async fn on_message(state: &AppState, thread: &models::Channel, author: u64) -> ApiResult<()> {
    let was_archived = thread.thread_metadata.as_ref().is_some_and(|m| m.archived);
    sqlx::query(
        "UPDATE threads SET message_count = message_count + 1, last_activity_at = CURRENT_TIMESTAMP(3), \
         archived = FALSE, archived_at = NULL WHERE channel_id = ?",
    )
    .bind(thread.id)
    .execute(&state.db)
    .await?;
    add_member(state, thread.id, author).await?;
    if was_archived {
        if let Some(t) = models::load_channel(&state.db, thread.id).await? {
            dispatch_thread(state, &t, "THREAD_UPDATE").await?;
        }
    }
    Ok(())
}

async fn dispatch_thread(
    state: &AppState,
    t: &models::Channel,
    event: &'static str,
) -> ApiResult<()> {
    let target = target_for(state, t).await?;
    state.gateway.dispatch(target, event, t);
    Ok(())
}

/// Tell someone they joined or left a thread, so their client can list it in the sidebar.
fn member_event(state: &AppState, t: &models::Channel, user_id: u64, joined: bool) {
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "THREAD_MEMBERS_UPDATE",
        json!({ "id": t.id.to_string(), "server_id": t.server_id.map(|s| s.to_string()), "joined": joined }),
    );
}

/// POST /channels/{id}/threads
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(b): Json<CreateThread>,
) -> ApiResult<Json<Value>> {
    let pid = id(&channel_id)?;
    let (parent, p) = visible_channel(&state, pid, user.id).await?;
    let Some(sid) = parent.server_id else {
        return Err(ApiError::bad("Threads only work in server channels."));
    };
    let posts = models::has_posts(parent.kind);
    let kind = if posts {
        channel_type::THREAD_PUBLIC
    } else {
        b.kind.unwrap_or(channel_type::THREAD_PUBLIC)
    };
    match parent.kind {
        channel_type::TEXT => {}
        channel_type::ANNOUNCEMENT if kind == channel_type::THREAD_PUBLIC => {}
        channel_type::FORUM | channel_type::MEDIA => {}
        _ => return Err(ApiError::bad("You can't start a thread here.")),
    }
    if kind != channel_type::THREAD_PUBLIC && kind != channel_type::THREAD_PRIVATE {
        return Err(ApiError::bad("type must be 11 (public) or 12 (private)."));
    }
    if posts {
        perms::require(p, perms::SEND_MESSAGES, "create posts here")?;
    } else if kind == channel_type::THREAD_PRIVATE {
        perms::require(p, perms::CREATE_PRIVATE_THREADS, "create private threads")?;
    } else {
        perms::require(p, perms::CREATE_PUBLIC_THREADS, "create threads")?;
    }
    if let Some(sid) = parent.server_id {
        crate::routes::moderation::check_can_talk(&state, sid, user.id).await?;
    }
    let name = clean_name(&b.name)?;
    let archive = b.auto_archive_minutes.unwrap_or(4320);
    if !ARCHIVE_CHOICES.contains(&archive) {
        return Err(ApiError::bad(
            "auto_archive_minutes must be 60, 1440, 4320 or 10080.",
        ));
    }
    let tags = if posts {
        check_tags(&parent, &b.applied_tags, p)?
    } else {
        Vec::new()
    };

    // A thread started from a message takes the message's id, like Discord.
    let from_message = match b.message_id.as_deref() {
        Some(m) if !posts => {
            let mid = id(m)?;
            if kind != channel_type::THREAD_PUBLIC {
                return Err(ApiError::bad("Threads started from a message are public."));
            }
            models::load_message(&state, pid, mid, user.id)
                .await?
                .ok_or(ApiError::NotFound("Message"))?;
            if models::load_channel(&state.db, mid).await?.is_some() {
                return Err(ApiError::Conflict(
                    "That message already has a thread.".into(),
                ));
            }
            Some(mid)
        }
        _ => None,
    };

    // Forum and media posts start with a message. Check it before creating anything.
    let starter = b.message.unwrap_or_default();
    let starter_content = starter.content.trim_end().to_owned();
    let attachment_ids: Vec<u64> = starter
        .attachment_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<_, _>>()?;
    if posts {
        if starter_content.trim().is_empty() && attachment_ids.is_empty() {
            return Err(ApiError::bad("Posts need a message."));
        }
        if parent.kind == channel_type::MEDIA && attachment_ids.is_empty() {
            return Err(ApiError::bad(
                "Media posts need at least one image or video.",
            ));
        }
        if starter_content.chars().count() > state.cfg.limits.message_length {
            return Err(ApiError::bad(format!(
                "Messages can be up to {} characters.",
                state.cfg.limits.message_length
            )));
        }
        if attachment_ids.len() > 10 {
            return Err(ApiError::bad("Up to 10 files per message."));
        }
        for aid in &attachment_ids {
            let ok: Option<(u64,)> = sqlx::query_as(
                "SELECT id FROM attachments WHERE id = ? AND channel_id = ? AND uploader_id = ? AND message_id IS NULL",
            )
            .bind(aid)
            .bind(pid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
            if ok.is_none() {
                return Err(ApiError::bad(
                    "One of the files is missing or already used. Upload it again.",
                ));
            }
        }
        crate::automod::check(
            &state,
            &parent,
            user.id,
            &format!("{name}\n{starter_content}"),
        )
        .await?;
    } else {
        crate::automod::check(&state, &parent, user.id, &name).await?;
    }

    let tid = from_message.unwrap_or_else(|| state.id());
    sqlx::query("INSERT INTO channels (id, server_id, type, name, parent_id, owner_id, position) VALUES (?, ?, ?, ?, ?, ?, 0)")
        .bind(tid)
        .bind(sid)
        .bind(kind)
        .bind(&name)
        .bind(pid)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    sqlx::query(
        "INSERT INTO threads (channel_id, auto_archive_minutes, applied_tags) VALUES (?, ?, ?)",
    )
    .bind(tid)
    .bind(archive)
    .bind(serde_json::to_string(&tags).unwrap())
    .execute(&state.db)
    .await?;
    add_member(&state, tid, user.id).await?;

    let thread = models::load_channel(&state.db, tid)
        .await?
        .ok_or(ApiError::NotFound("Thread"))?;
    dispatch_thread(&state, &thread, "THREAD_CREATE").await?;

    if posts {
        let mid = state.id();
        sqlx::query(
            "INSERT INTO messages (id, channel_id, author_id, content) VALUES (?, ?, ?, ?)",
        )
        .bind(mid)
        .bind(tid)
        .bind(user.id)
        .bind(&starter_content)
        .execute(&state.db)
        .await?;
        for aid in &attachment_ids {
            sqlx::query("UPDATE attachments SET message_id = ?, channel_id = ? WHERE id = ?")
                .bind(mid)
                .bind(tid)
                .bind(aid)
                .execute(&state.db)
                .await?;
        }
        sqlx::query("UPDATE threads SET message_count = 1 WHERE channel_id = ?")
            .bind(tid)
            .execute(&state.db)
            .await?;
        sqlx::query("UPDATE channels SET last_message_id = ? WHERE id IN (?, ?)")
            .bind(mid)
            .bind(tid)
            .bind(pid)
            .execute(&state.db)
            .await?;
        if let Some(mut msg) = models::load_message(&state, tid, mid, user.id).await? {
            msg.server_id = Some(sid.to_string());
            let target = target_for(&state, &thread).await?;
            state
                .gateway
                .dispatch(target.clone(), "MESSAGE_CREATE", &msg);
            crate::embeds::spawn_for_message(state.clone(), tid, mid, starter_content, target);
        }
    } else if let Some(mid) = from_message {
        // Tell the parent channel its message now has a thread.
        if let Some(mut msg) = models::load_message(&state, pid, mid, user.id).await? {
            msg.server_id = Some(sid.to_string());
            state
                .gateway
                .dispatch(target_for(&state, &parent).await?, "MESSAGE_UPDATE", &msg);
        }
    }
    let thread = models::load_channel(&state.db, tid)
        .await?
        .ok_or(ApiError::NotFound("Thread"))?;
    Ok(Json(serde_json::to_value(thread).unwrap()))
}

#[derive(Deserialize)]
pub struct UpdateThread {
    pub name: Option<String>,
    pub archived: Option<bool>,
    pub locked: Option<bool>,
    pub auto_archive_minutes: Option<u32>,
    pub applied_tags: Option<Vec<String>>,
}

/// PATCH /channels/{thread}: called from channels::update for threads.
pub async fn update(
    state: &AppState,
    user: &AuthUser,
    thread: models::Channel,
    p: u64,
    b: UpdateThread,
) -> ApiResult<models::Channel> {
    let manager = p & (perms::MANAGE_THREADS | perms::ADMINISTRATOR) != 0;
    let owner = thread.owner_id == Some(user.id);
    let meta = thread
        .thread_metadata
        .clone()
        .ok_or(ApiError::NotFound("Thread"))?;
    if !manager && !owner {
        return Err(ApiError::forbidden(
            "Only the thread's creator or a moderator can change it.",
        ));
    }
    if meta.locked && !manager {
        return Err(ApiError::forbidden("This thread is locked."));
    }
    if let Some(n) = b.name {
        sqlx::query("UPDATE channels SET name = ? WHERE id = ?")
            .bind(clean_name(&n)?)
            .bind(thread.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(l) = b.locked {
        if !manager {
            return Err(ApiError::forbidden("Only moderators can lock threads."));
        }
        sqlx::query("UPDATE threads SET locked = ? WHERE channel_id = ?")
            .bind(l)
            .bind(thread.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(a) = b.archived {
        sqlx::query(
            "UPDATE threads SET archived = ?, archived_at = IF(?, CURRENT_TIMESTAMP(3), NULL), \
             last_activity_at = IF(?, last_activity_at, CURRENT_TIMESTAMP(3)) WHERE channel_id = ?",
        )
        .bind(a)
        .bind(a)
        .bind(a)
        .bind(thread.id)
        .execute(&state.db)
        .await?;
    }
    if let Some(m) = b.auto_archive_minutes {
        if !ARCHIVE_CHOICES.contains(&m) {
            return Err(ApiError::bad(
                "auto_archive_minutes must be 60, 1440, 4320 or 10080.",
            ));
        }
        sqlx::query("UPDATE threads SET auto_archive_minutes = ? WHERE channel_id = ?")
            .bind(m)
            .bind(thread.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(tags) = b.applied_tags {
        let parent_id = thread.parent_id.ok_or(ApiError::NotFound("Channel"))?;
        let parent = models::load_channel(&state.db, parent_id)
            .await?
            .ok_or(ApiError::NotFound("Channel"))?;
        let pp = perms::channel_perms(&state.db, parent_id, user.id).await?;
        let tags = check_tags(&parent, &tags, pp)?;
        sqlx::query("UPDATE threads SET applied_tags = ? WHERE channel_id = ?")
            .bind(serde_json::to_string(&tags).unwrap())
            .bind(thread.id)
            .execute(&state.db)
            .await?;
    }
    let t = models::load_channel(&state.db, thread.id)
        .await?
        .ok_or(ApiError::NotFound("Thread"))?;
    dispatch_thread(state, &t, "THREAD_UPDATE").await?;
    Ok(t)
}

/// Validate and store a forum's tag list. Existing tag ids are kept; new tags get ids.
pub fn clean_forum_tags(state: &AppState, tags: Vec<ForumTag>) -> ApiResult<Vec<ForumTag>> {
    if tags.len() > MAX_TAGS_PER_FORUM {
        return Err(ApiError::bad(format!(
            "Up to {MAX_TAGS_PER_FORUM} tags per channel."
        )));
    }
    let mut out: Vec<ForumTag> = Vec::new();
    for mut t in tags {
        t.name = t.name.trim().chars().take(20).collect();
        if t.name.is_empty() {
            return Err(ApiError::bad("Tags need a name."));
        }
        if out.iter().any(|x| x.name.eq_ignore_ascii_case(&t.name)) {
            return Err(ApiError::bad(format!(
                "There's already a \"{}\" tag.",
                t.name
            )));
        }
        t.emoji = t
            .emoji
            .map(|e| e.chars().take(8).collect())
            .filter(|e: &String| !e.is_empty());
        if t.id.is_empty() || crate::ids::parse(&t.id).is_none() {
            t.id = state.id().to_string();
        }
        out.push(t);
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct ListQuery {
    archived: Option<bool>,
    before: Option<String>,
    limit: Option<u32>,
    tag: Option<String>,
    /// "activity" (default) or "created".
    sort: Option<String>,
}

/// GET /channels/{id}/threads: threads (or posts) in a channel, with each one's first message.
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let pid = id(&channel_id)?;
    let (parent, _) = visible_channel(&state, pid, user.id).await?;
    if parent.server_id.is_none() {
        return Ok(Json(json!({ "threads": [], "has_more": false })));
    }
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    let order = if q.sort.as_deref() == Some("created") {
        "c.id"
    } else {
        "t.last_activity_at"
    };
    let mut sql = String::from(
        "SELECT c.id FROM channels c JOIN threads t ON t.channel_id = c.id WHERE c.parent_id = ? AND t.archived = ?",
    );
    let before = q.before.as_deref().map(id).transpose()?;
    if before.is_some() {
        sql.push_str(" AND c.id < ?");
    }
    sql.push_str(&format!(" ORDER BY {order} DESC LIMIT ?"));
    let mut query = sqlx::query_as::<_, (u64,)>(&sql)
        .bind(pid)
        .bind(q.archived.unwrap_or(false));
    if let Some(b) = before {
        query = query.bind(b);
    }
    // Over-fetch a little: private threads the user can't see are skipped below.
    let ids: Vec<(u64,)> = query.bind(limit * 2 + 1).fetch_all(&state.db).await?;
    let mut out = Vec::new();
    let mut more = false;
    for (tid,) in ids {
        if out.len() as u32 >= limit {
            more = true;
            break;
        }
        if perms::channel_perms(&state.db, tid, user.id).await? & perms::VIEW_CHANNEL == 0 {
            continue;
        }
        let Some(t) = models::load_channel(&state.db, tid).await? else {
            continue;
        };
        if let Some(tag) = &q.tag {
            if !t
                .thread_metadata
                .as_ref()
                .is_some_and(|m| m.applied_tags.contains(tag))
            {
                continue;
            }
        }
        let first: Option<(u64,)> =
            sqlx::query_as("SELECT id FROM messages WHERE channel_id = ? ORDER BY id LIMIT 1")
                .bind(tid)
                .fetch_optional(&state.db)
                .await?;
        let first_message = match first {
            Some((mid,)) => models::load_message(&state, tid, mid, user.id).await?,
            None => None,
        };
        let owner = match t.owner_id {
            Some(o) => models::load_user(&state.db, o).await?,
            None => None,
        };
        let mut v = serde_json::to_value(&t).unwrap();
        v["first_message"] = serde_json::to_value(first_message).unwrap();
        v["owner"] = serde_json::to_value(owner).unwrap();
        out.push(v);
    }
    Ok(Json(json!({ "threads": out, "has_more": more })))
}

/// GET /channels/{thread}/thread-members
pub async fn members(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Vec<models::User>>> {
    let tid = id(&channel_id)?;
    let (t, _) = visible_channel(&state, tid, user.id).await?;
    if !models::is_thread(t.kind) {
        return Err(ApiError::bad("That isn't a thread."));
    }
    let ids: Vec<(u64,)> = sqlx::query_as(
        "SELECT user_id FROM thread_members WHERE channel_id = ? ORDER BY joined_at LIMIT 500",
    )
    .bind(tid)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (uid,) in ids {
        if let Some(u) = models::load_user(&state.db, uid).await? {
            out.push(u);
        }
    }
    Ok(Json(out))
}

/// PUT /channels/{thread}/thread-members/{user_id|@me}: join, or add someone to a private thread.
pub async fn add(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, target)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let tid = id(&channel_id)?;
    let (t, p) = visible_channel(&state, tid, user.id).await?;
    if !models::is_thread(t.kind) {
        return Err(ApiError::bad("That isn't a thread."));
    }
    let target = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    if target != user.id {
        perms::require(p, perms::SEND_MESSAGES, "add people to this thread")?;
        let sid = t.server_id.ok_or(ApiError::NotFound("Thread"))?;
        if models::load_member(&state.db, sid, target).await?.is_none() {
            return Err(ApiError::bad("They need to be in this server."));
        }
        // They need to be able to see the parent channel.
        let parent = t.parent_id.ok_or(ApiError::NotFound("Thread"))?;
        if perms::channel_perms(&state.db, parent, target).await? & perms::VIEW_CHANNEL == 0 {
            return Err(ApiError::bad(
                "They can't see the channel this thread is in.",
            ));
        }
    }
    if add_member(&state, tid, target).await? {
        if let Some(t) = models::load_channel(&state.db, tid).await? {
            // Private threads only become visible to them now.
            state
                .gateway
                .dispatch(Target::Users(vec![target]), "THREAD_CREATE", &t);
        }
        member_event(&state, &t, target, true);
    }
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /channels/{thread}/thread-members/{user_id|@me}: leave, or remove someone (moderators).
pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, target)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let tid = id(&channel_id)?;
    let (t, p) = visible_channel(&state, tid, user.id).await?;
    if !models::is_thread(t.kind) {
        return Err(ApiError::bad("That isn't a thread."));
    }
    let target = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    if target != user.id
        && p & (perms::MANAGE_THREADS | perms::ADMINISTRATOR) == 0
        && t.owner_id != Some(user.id)
    {
        return Err(ApiError::forbidden(
            "Only moderators can remove people from threads.",
        ));
    }
    sqlx::query("DELETE FROM thread_members WHERE channel_id = ? AND user_id = ?")
        .bind(tid)
        .bind(target)
        .execute(&state.db)
        .await?;
    member_event(&state, &t, target, false);
    if t.kind == channel_type::THREAD_PRIVATE {
        state.gateway.dispatch(
            Target::Users(vec![target]),
            "THREAD_DELETE",
            json!({ "id": tid.to_string(), "parent_id": t.parent_id.map(|p| p.to_string()), "server_id": t.server_id.map(|s| s.to_string()) }),
        );
    }
    Ok(Json(json!({ "ok": true })))
}

/// Archive threads that have been quiet longer than their auto-archive time.
pub async fn archive_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
    loop {
        tick.tick().await;
        // In a cluster only one node runs this.
        if !state.gateway.is_leader() {
            continue;
        }
        let due: Result<Vec<(u64,)>, _> = sqlx::query_as(
            "SELECT channel_id FROM threads WHERE archived = FALSE \
             AND last_activity_at < (CURRENT_TIMESTAMP(3) - INTERVAL auto_archive_minutes MINUTE) LIMIT 500",
        )
        .fetch_all(&state.db)
        .await;
        let Ok(due) = due else { continue };
        for (tid,) in due {
            let _ = sqlx::query("UPDATE threads SET archived = TRUE, archived_at = CURRENT_TIMESTAMP(3) WHERE channel_id = ?")
                .bind(tid)
                .execute(&state.db)
                .await;
            if let Ok(Some(t)) = models::load_channel(&state.db, tid).await {
                let _ = dispatch_thread(&state, &t, "THREAD_UPDATE").await;
            }
        }
    }
}
