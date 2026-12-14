//! Moderation: bans and softbans, timeouts, bulk deletes, mod notes, and a member's history.

use super::channels::{target_for, visible_channel};
use super::id;
use super::servers::{member_perms, owner_of, top_position};
use crate::audit::{self, Reason};
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models;
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Send a member their server again (permissions included) after something changed what they can do.
pub async fn resync(state: &AppState, server_id: u64, user_id: u64) {
    if let Ok(Some(p)) = server_payload(state, server_id, user_id).await {
        state
            .gateway
            .dispatch(Target::Users(vec![user_id]), "SERVER_CREATE", &p);
    }
}

/// Check that `actor` may act on `target`: not themselves, not the owner, and only people below
/// their highest role.
pub async fn check_target(
    state: &AppState,
    server_id: u64,
    actor: u64,
    target: u64,
    what: &str,
) -> ApiResult<()> {
    if target == actor {
        return Err(ApiError::bad(format!("You can't {what} yourself.")));
    }
    if target == owner_of(state, server_id).await? {
        return Err(ApiError::forbidden(format!(
            "You can't {what} the server owner."
        )));
    }
    if models::load_member(&state.db, server_id, target)
        .await?
        .is_some()
        && top_position(state, server_id, target).await?
            >= top_position(state, server_id, actor).await?
    {
        return Err(ApiError::forbidden(format!(
            "You can only {what} members below your highest role."
        )));
    }
    Ok(())
}

/// Remove someone from a server's member list and tell everyone (used by kick and ban).
pub async fn remove_member(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<()> {
    let Some(m) = models::load_member(&state.db, server_id, user_id).await? else {
        return Ok(());
    };
    crate::voice::disconnect(state, user_id, Some(server_id)).await;
    if m.user.bot {
        // Kicking or banning a bot takes its app (commands, role) out of the server too.
        crate::routes::apps::remove_from_server(state, server_id, user_id, None).await?;
        return Ok(());
    }
    state.gateway.dispatch(
        Target::Server(server_id),
        "MEMBER_REMOVE",
        json!({ "server_id": server_id.to_string(), "user": m.user }),
    );
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "SERVER_DELETE",
        json!({ "id": server_id.to_string() }),
    );
    sqlx::query("DELETE FROM members WHERE server_id = ? AND user_id = ?")
        .bind(server_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM member_roles WHERE server_id = ? AND user_id = ?")
        .bind(server_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Set or clear a timeout. Timed-out members can read but not talk, react, or join calls.
pub async fn apply_timeout(
    state: &AppState,
    server_id: u64,
    user_id: u64,
    until: Option<DateTime<Utc>>,
) -> ApiResult<models::Member> {
    sqlx::query(
        "UPDATE members SET communication_disabled_until = ? WHERE server_id = ? AND user_id = ?",
    )
    .bind(until)
    .bind(server_id)
    .bind(user_id)
    .execute(&state.db)
    .await?;
    let m = models::load_member(&state.db, server_id, user_id)
        .await?
        .ok_or(ApiError::NotFound("Member"))?;
    state
        .gateway
        .dispatch(Target::Server(server_id), "MEMBER_UPDATE", &m);
    resync(state, server_id, user_id).await;
    if until.is_some() {
        crate::voice::disconnect(state, user_id, Some(server_id)).await;
    }
    Ok(m)
}

#[derive(Deserialize)]
pub struct TimeoutBody {
    /// How long, up to 28 days. 0 removes the timeout.
    seconds: u64,
}

/// PUT /servers/{id}/members/{user_id}/timeout
pub async fn timeout(
    State(state): State<AppState>,
    user: AuthUser,
    Reason(reason): Reason,
    Path((server_id, target)): Path<(String, String)>,
    Json(b): Json<TimeoutBody>,
) -> ApiResult<Json<models::Member>> {
    let (sid, target) = (id(&server_id)?, id(&target)?);
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::MODERATE_MEMBERS,
        "time out members",
    )?;
    check_target(&state, sid, user.id, target, "time out").await?;
    if b.seconds > 28 * 86400 {
        return Err(ApiError::bad("Timeouts can be up to 28 days."));
    }
    if member_perms(&state, sid, target).await? & perms::ADMINISTRATOR != 0 && b.seconds > 0 {
        return Err(ApiError::bad("Administrators can't be timed out."));
    }
    let until = (b.seconds > 0).then(|| Utc::now() + chrono::Duration::seconds(b.seconds as i64));
    let m = apply_timeout(&state, sid, target, until).await?;
    audit::log(
        &state,
        sid,
        Some(user.id),
        if until.is_some() {
            "member_timeout"
        } else {
            "member_timeout_remove"
        },
        Some(target),
        reason.as_deref(),
        json!({ "seconds": b.seconds, "until": until }),
    )
    .await;
    Ok(Json(m))
}

#[derive(Deserialize, Default)]
pub struct BanBody {
    /// Also delete their messages from the last N seconds (up to 7 days).
    #[serde(default)]
    delete_message_seconds: u64,
    /// Ban, delete messages, then unban straight away: a kick that cleans up.
    #[serde(default)]
    softban: bool,
    /// The reason can also come in the body.
    reason: Option<String>,
}

/// Delete a user's recent messages across a server. Returns how many went.
async fn purge_recent(
    state: &AppState,
    server_id: u64,
    user_id: u64,
    seconds: u64,
) -> ApiResult<usize> {
    if seconds == 0 {
        return Ok(0);
    }
    let rows: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT m.id, m.channel_id FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE c.server_id = ? AND m.author_id = ? AND m.created_at > (CURRENT_TIMESTAMP(3) - INTERVAL ? SECOND)",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(seconds.min(7 * 86400))
    .fetch_all(&state.db)
    .await?;
    let mut by_channel: HashMap<u64, Vec<u64>> = HashMap::new();
    for (mid, cid) in &rows {
        by_channel.entry(*cid).or_default().push(*mid);
    }
    for (cid, ids) in by_channel {
        delete_many(state, cid, &ids).await?;
    }
    Ok(rows.len())
}

/// Delete messages in one channel, their files too, and send MESSAGE_DELETE_BULK.
async fn delete_many(state: &AppState, channel_id: u64, ids: &[u64]) -> ApiResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let ch = models::load_channel(&state.db, channel_id)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    let list = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT id FROM attachments WHERE message_id IN ({list})");
    let mut q = sqlx::query_as::<_, (u64,)>(&sql);
    for i in ids {
        q = q.bind(i);
    }
    let files: Vec<u64> = q
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect();
    let sql = format!("DELETE FROM messages WHERE channel_id = ? AND id IN ({list})");
    let mut d = sqlx::query(&sql).bind(channel_id);
    for i in ids {
        d = d.bind(i);
    }
    d.execute(&state.db).await?;
    super::attachments::delete_files(state, &files).await;
    state.gateway.dispatch(
        target_for(state, &ch).await?,
        "MESSAGE_DELETE_BULK",
        json!({
            "ids": ids.iter().map(|i| i.to_string()).collect::<Vec<_>>(),
            "channel_id": channel_id.to_string(),
            "server_id": ch.server_id.map(|s| s.to_string()),
        }),
    );
    Ok(())
}

/// PUT /servers/{id}/bans/{user_id}
pub async fn ban(
    State(state): State<AppState>,
    user: AuthUser,
    Reason(header_reason): Reason,
    Path((server_id, target)): Path<(String, String)>,
    body: Option<Json<BanBody>>,
) -> ApiResult<Json<Value>> {
    let (sid, target) = (id(&server_id)?, id(&target)?);
    let b = body.map(|b| b.0).unwrap_or_default();
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::BAN_MEMBERS,
        "ban members",
    )?;
    check_target(&state, sid, user.id, target, "ban").await?;
    if models::load_user(&state.db, target).await?.is_none() {
        return Err(ApiError::NotFound("User"));
    }
    let reason = header_reason.or(b.reason.map(|r| r.trim().chars().take(512).collect()));
    sqlx::query(
        "INSERT INTO bans (server_id, user_id, reason, moderator_id) VALUES (?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE reason = VALUES(reason), moderator_id = VALUES(moderator_id)",
    )
    .bind(sid)
    .bind(target)
    .bind(&reason)
    .bind(user.id)
    .execute(&state.db)
    .await?;
    remove_member(&state, sid, target).await?;
    let deleted = purge_recent(&state, sid, target, b.delete_message_seconds).await?;
    if b.softban {
        sqlx::query("DELETE FROM bans WHERE server_id = ? AND user_id = ?")
            .bind(sid)
            .bind(target)
            .execute(&state.db)
            .await?;
    }
    audit::log(
        &state,
        sid,
        Some(user.id),
        if b.softban {
            "member_softban"
        } else {
            "member_ban_add"
        },
        Some(target),
        reason.as_deref(),
        json!({ "messages_deleted": deleted }),
    )
    .await;
    Ok(Json(json!({ "ok": true, "messages_deleted": deleted })))
}

/// DELETE /servers/{id}/bans/{user_id}
pub async fn unban(
    State(state): State<AppState>,
    user: AuthUser,
    Reason(reason): Reason,
    Path((server_id, target)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (sid, target) = (id(&server_id)?, id(&target)?);
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::BAN_MEMBERS,
        "unban members",
    )?;
    let n = sqlx::query("DELETE FROM bans WHERE server_id = ? AND user_id = ?")
        .bind(sid)
        .bind(target)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("Ban"));
    }
    audit::log(
        &state,
        sid,
        Some(user.id),
        "member_ban_remove",
        Some(target),
        reason.as_deref(),
        Value::Null,
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

/// GET /servers/{id}/bans
pub async fn bans(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::BAN_MEMBERS,
        "see bans",
    )?;
    let rows: Vec<(u64, Option<String>, u64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT user_id, reason, moderator_id, created_at FROM bans WHERE server_id = ? ORDER BY created_at DESC LIMIT 1000",
    )
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (uid, reason, moderator, at) in rows {
        let u = models::load_user(&state.db, uid).await?;
        out.push(json!({ "user": u, "user_id": uid.to_string(), "reason": reason, "moderator_id": moderator.to_string(), "created_at": at }));
    }
    Ok(Json(out))
}

pub async fn is_banned(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<bool> {
    let r: Option<(u64,)> =
        sqlx::query_as("SELECT user_id FROM bans WHERE server_id = ? AND user_id = ?")
            .bind(server_id)
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(r.is_some())
}

#[derive(Deserialize)]
pub struct BulkDelete {
    messages: Vec<String>,
}

/// POST /channels/{id}/messages/bulk-delete
pub async fn bulk_delete(
    State(state): State<AppState>,
    user: AuthUser,
    Reason(reason): Reason,
    Path(channel_id): Path<String>,
    Json(b): Json<BulkDelete>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let Some(sid) = ch.server_id else {
        return Err(ApiError::bad("Bulk delete only works in server channels."));
    };
    perms::require(p, perms::MANAGE_MESSAGES, "delete messages")?;
    if b.messages.is_empty() || b.messages.len() > 100 {
        return Err(ApiError::bad("Pick between 1 and 100 messages."));
    }
    let wanted: Vec<u64> = b.messages.iter().map(|s| id(s)).collect::<Result<_, _>>()?;
    // Only messages that really are in this channel.
    let list = wanted.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT id FROM messages WHERE channel_id = ? AND id IN ({list})");
    let mut q = sqlx::query_as::<_, (u64,)>(&sql).bind(cid);
    for w in &wanted {
        q = q.bind(w);
    }
    let ids: Vec<u64> = q
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|r| r.0)
        .collect();
    delete_many(&state, cid, &ids).await?;
    audit::log(
        &state,
        sid,
        Some(user.id),
        "message_bulk_delete",
        None,
        reason.as_deref(),
        json!({ "channel_id": cid.to_string(), "count": ids.len() }),
    )
    .await;
    Ok(Json(json!({ "deleted": ids.len() })))
}

// ---------- Mod notes and history ----------

async fn require_mod(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<()> {
    let p = member_perms(state, server_id, user_id).await?;
    if p & (perms::MODERATE_MEMBERS
        | perms::KICK_MEMBERS
        | perms::BAN_MEMBERS
        | perms::ADMINISTRATOR)
        == 0
    {
        return Err(ApiError::forbidden(
            "Only moderators can see notes and moderation history.",
        ));
    }
    Ok(())
}

async fn load_notes(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<(u64, u64, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, author_id, content, created_at FROM member_notes WHERE server_id = ? AND user_id = ? ORDER BY id DESC LIMIT 200",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (nid, author, content, at) in rows {
        let a = models::load_user(&state.db, author).await?;
        out.push(
            json!({ "id": nid.to_string(), "author": a, "content": content, "created_at": at }),
        );
    }
    Ok(out)
}

/// GET /servers/{id}/members/{user_id}/moderation: notes, past actions, and whether they're banned.
pub async fn history(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (sid, target) = (id(&server_id)?, id(&target)?);
    require_mod(&state, sid, user.id).await?;
    let f: audit::Filter =
        serde_json::from_value(json!({ "target_id": target.to_string(), "limit": 100 })).unwrap();
    let log = audit::with_users(&state, audit::entries(&state, sid, &f).await?).await?;
    Ok(Json(json!({
        "notes": load_notes(&state, sid, target).await?,
        "history": log["entries"],
        "users": log["users"],
        "banned": is_banned(&state, sid, target).await?,
        "member": models::load_member(&state.db, sid, target).await?,
    })))
}

#[derive(Deserialize)]
pub struct NoteBody {
    content: String,
}

/// POST /servers/{id}/members/{user_id}/notes
pub async fn add_note(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target)): Path<(String, String)>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<Vec<Value>>> {
    let (sid, target) = (id(&server_id)?, id(&target)?);
    require_mod(&state, sid, user.id).await?;
    let content: String = b.content.trim().chars().take(1000).collect();
    if content.is_empty() {
        return Err(ApiError::bad("Notes can't be empty."));
    }
    sqlx::query("INSERT INTO member_notes (id, server_id, user_id, author_id, content) VALUES (?, ?, ?, ?, ?)")
        .bind(state.id())
        .bind(sid)
        .bind(target)
        .bind(user.id)
        .bind(&content)
        .execute(&state.db)
        .await?;
    Ok(Json(load_notes(&state, sid, target).await?))
}

/// DELETE /servers/{id}/members/{user_id}/notes/{note_id}
pub async fn delete_note(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target, note)): Path<(String, String, String)>,
) -> ApiResult<Json<Vec<Value>>> {
    let (sid, target, note) = (id(&server_id)?, id(&target)?, id(&note)?);
    require_mod(&state, sid, user.id).await?;
    sqlx::query("DELETE FROM member_notes WHERE id = ? AND server_id = ? AND user_id = ?")
        .bind(note)
        .bind(sid)
        .bind(target)
        .execute(&state.db)
        .await?;
    Ok(Json(load_notes(&state, sid, target).await?))
}

/// Verification level 2 and up: members without a role wait 10 minutes after joining before they
/// can talk. (Timeouts are handled by permissions.)
pub async fn check_can_talk(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<()> {
    let row: Option<(u8, u64, i64, i64)> = sqlx::query_as(
        "SELECT s.verification_level, s.owner_id, TIMESTAMPDIFF(SECOND, m.joined_at, CURRENT_TIMESTAMP(3)), \
         (SELECT COUNT(*) FROM member_roles r WHERE r.server_id = m.server_id AND r.user_id = m.user_id) \
         FROM members m JOIN servers s ON s.id = m.server_id WHERE m.server_id = ? AND m.user_id = ?",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((level, owner, secs, roles)) = row else {
        return Ok(());
    };
    if level >= 2 && owner != user_id && roles == 0 && secs < 600 {
        let wait = (600 - secs + 59) / 60;
        return Err(ApiError::forbidden(format!(
            "New members can talk here after 10 minutes. About {wait} more minute{} to go.",
            if wait == 1 { "" } else { "s" }
        )));
    }
    Ok(())
}
