//! Mentions, read states (unread markers and mention badges), pins, and message search.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use super::id;
use crate::models::{self, channel_type, Channel, Mentions};
use crate::perms;
use crate::state::AppState;

use super::channels::{target_for, visible_channel};

/// System message type for "X pinned a message".
pub const PIN_MESSAGE_TYPE: u8 = 6;
const MAX_PINS: i64 = 50;
const MAX_MENTIONS: usize = 50;

/// Pull `<@id>`, `<@&id>`, `@everyone`, and `@here` out of a message.
fn scan(content: &str) -> (Vec<u64>, Vec<u64>, bool) {
    let (mut users, mut roles) = (Vec::new(), Vec::new());
    let mut rest = content;
    while let Some(i) = rest.find("<@") {
        rest = &rest[i + 2..];
        let (is_role, body) = match rest.strip_prefix('&') {
            Some(b) => (true, b),
            None => (false, rest.strip_prefix('!').unwrap_or(rest)),
        };
        let digits: String = body.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !body[digits.len()..].starts_with('>') {
            continue;
        }
        if let Ok(n) = digits.parse::<u64>() {
            let list = if is_role { &mut roles } else { &mut users };
            if !list.contains(&n) && list.len() < MAX_MENTIONS {
                list.push(n);
            }
        }
    }
    let everyone = content.contains("@everyone") || content.contains("@here");
    (users, roles, everyone)
}

/// Work out who a new message mentions. Only real members and mentionable roles count, and
/// `@everyone` needs the Mention Everyone permission.
pub async fn parse(
    state: &AppState,
    ch: &Channel,
    p: u64,
    author: u64,
    content: &str,
    reply_author: Option<u64>,
) -> ApiResult<Mentions> {
    let (users, roles, everyone) = scan(content);
    let mut out = Mentions::default();
    for u in users.into_iter().chain(reply_author) {
        if u == author || out.users.contains(&u) {
            continue;
        }
        let present: Option<(u64,)> = match ch.server_id {
            Some(sid) => {
                sqlx::query_as("SELECT user_id FROM members WHERE server_id = ? AND user_id = ?")
                    .bind(sid)
                    .bind(u)
                    .fetch_optional(&state.db)
                    .await?
            }
            None => {
                sqlx::query_as(
                    "SELECT user_id FROM channel_recipients WHERE channel_id = ? AND user_id = ?",
                )
                .bind(ch.id)
                .bind(u)
                .fetch_optional(&state.db)
                .await?
            }
        };
        if present.is_some() {
            out.users.push(u);
        }
    }
    if let Some(sid) = ch.server_id {
        for r in roles {
            let row: Option<(bool,)> =
                sqlx::query_as("SELECT mentionable FROM roles WHERE id = ? AND server_id = ?")
                    .bind(r)
                    .bind(sid)
                    .fetch_optional(&state.db)
                    .await?;
            if let Some((mentionable,)) = row {
                if mentionable || p & perms::MENTION_EVERYONE != 0 {
                    out.roles.push(r);
                }
            }
        }
        out.everyone = everyone && p & perms::MENTION_EVERYONE != 0;
    }
    Ok(out)
}

pub fn is_empty(m: &Mentions) -> bool {
    m.users.is_empty() && m.roles.is_empty() && !m.everyone
}

/// After a message is sent: the author has read it, and mentioned people (everyone else, in DMs)
/// get a mention badge. Runs in the background so big servers don't slow down sending.
pub fn after_send(state: AppState, ch: Channel, mid: u64, author: u64, mentions: Mentions) {
    tokio::spawn(async move {
        if let Err(e) = record(&state, &ch, mid, author, &mentions).await {
            tracing::warn!("read state update failed: {e:?}");
        }
    });
}

async fn record(
    state: &AppState,
    ch: &Channel,
    mid: u64,
    author: u64,
    mentions: &Mentions,
) -> ApiResult<()> {
    let db = &state.db;
    sqlx::query(
        "INSERT INTO read_states (user_id, channel_id, last_read_id) VALUES (?, ?, ?) \
         ON DUPLICATE KEY UPDATE last_read_id = GREATEST(last_read_id, VALUES(last_read_id))",
    )
    .bind(author)
    .bind(ch.id)
    .bind(mid)
    .execute(db)
    .await?;
    let mut targets: Vec<u64> = Vec::new();
    match ch.server_id {
        None => {
            let rows: Vec<(u64,)> =
                sqlx::query_as("SELECT user_id FROM channel_recipients WHERE channel_id = ?")
                    .bind(ch.id)
                    .fetch_all(db)
                    .await?;
            targets = rows.into_iter().map(|r| r.0).collect();
        }
        Some(sid) => {
            if mentions.everyone {
                let rows: Vec<(u64,)> = sqlx::query_as(
                    "SELECT user_id FROM members WHERE server_id = ? LIMIT 5000",
                )
                .bind(sid)
                .fetch_all(db)
                .await?;
                targets = rows.into_iter().map(|r| r.0).collect();
            } else {
                targets.extend(&mentions.users);
                for r in &mentions.roles {
                    let rows: Vec<(u64,)> =
                        sqlx::query_as("SELECT user_id FROM member_roles WHERE server_id = ? AND role_id = ?")
                            .bind(sid)
                            .bind(r)
                            .fetch_all(db)
                            .await?;
                    targets.extend(rows.into_iter().map(|r| r.0));
                }
            }
        }
    }
    targets.sort_unstable();
    targets.dedup();
    for u in targets {
        if u == author {
            continue;
        }
        if ch.server_id.is_some()
            && perms::channel_perms(db, ch.id, u).await? & perms::VIEW_CHANNEL == 0
        {
            continue;
        }
        sqlx::query(
            "INSERT INTO read_states (user_id, channel_id, mention_count) VALUES (?, ?, 1) \
             ON DUPLICATE KEY UPDATE mention_count = mention_count + 1",
        )
        .bind(u)
        .bind(ch.id)
        .execute(db)
        .await?;
    }
    Ok(())
}

/// Read states for READY: what you've read in each channel, and unread mentions.
pub async fn read_states(state: &AppState, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<(u64, u64, u32)> = sqlx::query_as(
        "SELECT channel_id, last_read_id, mention_count FROM read_states WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(c, l, m)| json!({ "channel_id": c.to_string(), "last_read_id": l.to_string(), "mention_count": m }))
        .collect())
}

/// POST /channels/{id}/messages/{id}/ack: mark a channel read up to a message.
pub async fn ack(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    visible_channel(&state, cid, user.id).await?;
    sqlx::query(
        "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES (?, ?, ?, 0) \
         ON DUPLICATE KEY UPDATE last_read_id = GREATEST(last_read_id, VALUES(last_read_id)), mention_count = 0",
    )
    .bind(user.id)
    .bind(cid)
    .bind(mid)
    .execute(&state.db)
    .await?;
    let payload = json!({ "channel_id": cid.to_string(), "message_id": mid.to_string() });
    state
        .gateway
        .dispatch(Target::Users(vec![user.id]), "MESSAGE_ACK", &payload);
    Ok(Json(payload))
}

/// POST /servers/{id}/ack: mark every channel in a server read.
pub async fn ack_server(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    if perms::server_perms(&state.db, sid, user.id).await?.is_none() {
        return Err(ApiError::NotFound("Server"));
    }
    let chans: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT id, last_message_id FROM channels WHERE server_id = ? AND last_message_id IS NOT NULL",
    )
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    let mut acked = Vec::new();
    for (cid, last) in chans {
        if perms::channel_perms(&state.db, cid, user.id).await? & perms::VIEW_CHANNEL == 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO read_states (user_id, channel_id, last_read_id, mention_count) VALUES (?, ?, ?, 0) \
             ON DUPLICATE KEY UPDATE last_read_id = GREATEST(last_read_id, VALUES(last_read_id)), mention_count = 0",
        )
        .bind(user.id)
        .bind(cid)
        .bind(last)
        .execute(&state.db)
        .await?;
        let payload = json!({ "channel_id": cid.to_string(), "message_id": last.to_string() });
        state
            .gateway
            .dispatch(Target::Users(vec![user.id]), "MESSAGE_ACK", &payload);
        acked.push(cid.to_string());
    }
    Ok(Json(json!({ "channels": acked })))
}

/* ---------- Pins ---------- */

async fn load_list(state: &AppState, sql: &str, binds: &[u64], viewer: u64) -> ApiResult<Vec<models::Message>> {
    let mut q = sqlx::query_as::<_, models::Message>(sql);
    for b in binds {
        q = q.bind(b);
    }
    let mut msgs = q.fetch_all(&state.db).await?;
    models::hydrate_messages(state, &mut msgs, viewer).await?;
    Ok(msgs)
}

/// GET /channels/{id}/pins
pub async fn pins(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Vec<models::Message>>> {
    let cid = id(&channel_id)?;
    let (_, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "read message history here")?;
    let sql = format!(
        "SELECT {} FROM messages WHERE channel_id = ? AND pinned ORDER BY pinned_at DESC LIMIT 50",
        models::MESSAGE_COLS
    );
    Ok(Json(load_list(&state, &sql, &[cid], user.id).await?))
}

async fn can_pin(state: &AppState, cid: u64, user_id: u64) -> ApiResult<Channel> {
    let (ch, p) = visible_channel(state, cid, user_id).await?;
    if ch.server_id.is_some() {
        perms::require(p, perms::MANAGE_MESSAGES, "pin messages here")?;
    }
    Ok(ch)
}

async fn announce(state: &AppState, ch: &Channel, mid: u64, viewer: u64) -> ApiResult<()> {
    let target = target_for(state, ch).await?;
    if let Some(mut msg) = models::load_message(state, ch.id, mid, viewer).await? {
        msg.server_id = ch.server_id.map(|s| s.to_string());
        state.gateway.dispatch(target.clone(), "MESSAGE_UPDATE", &msg);
    }
    state.gateway.dispatch(
        target,
        "CHANNEL_PINS_UPDATE",
        &json!({ "channel_id": ch.id.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) }),
    );
    Ok(())
}

/// PUT /channels/{id}/pins/{message_id}
pub async fn pin(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let ch = can_pin(&state, cid, user.id).await?;
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if msg.pinned {
        return Ok(Json(json!({ "pinned": true })));
    }
    if msg.kind != 0 {
        return Err(ApiError::bad("System messages can't be pinned."));
    }
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM messages WHERE channel_id = ? AND pinned")
            .bind(cid)
            .fetch_one(&state.db)
            .await?;
    if count >= MAX_PINS {
        return Err(ApiError::bad(format!(
            "A channel can have up to {MAX_PINS} pins. Unpin one first."
        )));
    }
    sqlx::query("UPDATE messages SET pinned = TRUE, pinned_at = CURRENT_TIMESTAMP(3) WHERE id = ?")
        .bind(mid)
        .execute(&state.db)
        .await?;
    announce(&state, &ch, mid, user.id).await?;
    // "X pinned a message" in the channel, pointing at the pinned message.
    let sys = state.id();
    sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, type, reply_to_id) VALUES (?, ?, ?, '', ?, ?)",
    )
    .bind(sys)
    .bind(cid)
    .bind(user.id)
    .bind(PIN_MESSAGE_TYPE)
    .bind(mid)
    .execute(&state.db)
    .await?;
    if let Some(mut m) = models::load_message(&state, cid, sys, user.id).await? {
        m.server_id = ch.server_id.map(|s| s.to_string());
        state
            .gateway
            .dispatch(target_for(&state, &ch).await?, "MESSAGE_CREATE", &m);
    }
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "message_pin",
            Some(msg.author_id),
            None,
            json!({ "channel_id": cid.to_string(), "message_id": mid.to_string() }),
        )
        .await;
    }
    Ok(Json(json!({ "pinned": true })))
}

/// DELETE /channels/{id}/pins/{message_id}
pub async fn unpin(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let ch = can_pin(&state, cid, user.id).await?;
    let done = sqlx::query(
        "UPDATE messages SET pinned = FALSE, pinned_at = NULL WHERE id = ? AND channel_id = ? AND pinned",
    )
    .bind(mid)
    .bind(cid)
    .execute(&state.db)
    .await?
    .rows_affected();
    if done > 0 {
        announce(&state, &ch, mid, user.id).await?;
        if let Some(sid) = ch.server_id {
            crate::audit::log(
                &state,
                sid,
                Some(user.id),
                "message_unpin",
                None,
                None,
                json!({ "channel_id": cid.to_string(), "message_id": mid.to_string() }),
            )
            .await;
        }
    }
    Ok(Json(json!({ "pinned": false })))
}

/* ---------- Search ---------- */

#[derive(Deserialize, Default)]
pub struct SearchQuery {
    /// Words to look for in the message text.
    #[serde(default)]
    q: String,
    author_id: Option<String>,
    channel_id: Option<String>,
    mentions: Option<String>,
    /// link, file, image, video, or embed
    has: Option<String>,
    pinned: Option<bool>,
    /// Snowflake bounds (also accepts ISO dates on the client side by converting).
    before: Option<String>,
    after: Option<String>,
    #[serde(default)]
    offset: u32,
}

const PAGE: u32 = 25;

fn like(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

async fn run_search(
    state: &AppState,
    viewer: u64,
    channels: &[u64],
    q: &SearchQuery,
) -> ApiResult<Value> {
    if channels.is_empty() {
        return Ok(json!({ "total": 0, "messages": [] }));
    }
    let ids = channels.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    // Channel ids are numbers we produced, so putting them in the SQL is safe.
    let mut wh = vec![format!("m.channel_id IN ({ids})"), "m.type = 0".to_owned()];
    let mut text_binds: Vec<String> = Vec::new();
    let mut num_binds: Vec<u64> = Vec::new();
    for word in q.q.split_whitespace().take(8) {
        wh.push("m.content LIKE ?".into());
        text_binds.push(like(word));
    }
    let mut nums: Vec<(&str, u64)> = Vec::new();
    if let Some(a) = &q.author_id {
        nums.push(("m.author_id = ?", id(a)?));
    }
    if let Some(c) = &q.channel_id {
        nums.push(("m.channel_id = ?", id(c)?));
    }
    if let Some(b) = &q.before {
        nums.push(("m.id < ?", id(b)?));
    }
    if let Some(a) = &q.after {
        nums.push(("m.id > ?", id(a)?));
    }
    for (clause, v) in &nums {
        wh.push((*clause).into());
        num_binds.push(*v);
    }
    if let Some(u) = &q.mentions {
        wh.push("m.mentions LIKE ?".into());
        text_binds.push(like(&id(u)?.to_string()));
    }
    if q.pinned == Some(true) {
        wh.push("m.pinned".into());
    }
    match q.has.as_deref() {
        Some("link") => wh.push("(m.content LIKE '%http://%' OR m.content LIKE '%https://%')".into()),
        Some("file") => wh.push("EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id)".into()),
        Some("image") => wh.push(
            "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.content_type LIKE 'image/%')".into(),
        ),
        Some("video") => wh.push(
            "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.content_type LIKE 'video/%')".into(),
        ),
        Some("embed") => wh.push("m.embeds IS NOT NULL".into()),
        Some(_) => return Err(ApiError::bad("has can be link, file, image, video, or embed.")),
        None => {}
    }
    let where_sql = wh.join(" AND ");
    // Text binds come first in the WHERE clause order above only for words; keep order exact.
    let count_sql = format!("SELECT COUNT(*) FROM messages m WHERE {where_sql}");
    let list_sql = format!(
        "SELECT {} FROM messages m WHERE {where_sql} ORDER BY m.id DESC LIMIT {PAGE} OFFSET {}",
        models::MESSAGE_COLS
            .split(", ")
            .map(|c| format!("m.{c}"))
            .collect::<Vec<_>>()
            .join(", "),
        q.offset.min(5000)
    );
    // Bind in clause order: words, numeric filters, then the mention filter.
    let words = q.q.split_whitespace().take(8).count();
    let mut cq = sqlx::query_as::<_, (i64,)>(&count_sql);
    let mut lq = sqlx::query_as::<_, models::Message>(&list_sql);
    for t in &text_binds[..words] {
        cq = cq.bind(t);
        lq = lq.bind(t);
    }
    for n in &num_binds {
        cq = cq.bind(n);
        lq = lq.bind(n);
    }
    for t in &text_binds[words..] {
        cq = cq.bind(t);
        lq = lq.bind(t);
    }
    let (total,) = cq.fetch_one(state.read_db()).await?;
    let mut msgs = lq.fetch_all(state.read_db()).await?;
    models::hydrate_messages(state, &mut msgs, viewer).await?;
    Ok(json!({ "total": total, "messages": msgs }))
}

/// GET /servers/{id}/messages/search
pub async fn search_server(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    if perms::server_perms(&state.db, sid, user.id).await?.is_none() {
        return Err(ApiError::NotFound("Server"));
    }
    let all: Vec<(u64, u8)> = sqlx::query_as("SELECT id, type FROM channels WHERE server_id = ?")
        .bind(sid)
        .fetch_all(&state.db)
        .await?;
    let mut visible = Vec::new();
    for (cid, kind) in all {
        if matches!(kind, channel_type::CATEGORY | channel_type::VOICE | channel_type::STAGE) {
            continue;
        }
        let p = perms::channel_perms(&state.db, cid, user.id).await?;
        if p & perms::VIEW_CHANNEL != 0 && p & perms::READ_MESSAGE_HISTORY != 0 {
            visible.push(cid);
        }
    }
    Ok(Json(run_search(&state, user.id, &visible, &q).await?))
}

/// GET /channels/{id}/messages/search (DMs and group DMs, or one channel)
pub async fn search_channel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (_, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "read message history here")?;
    Ok(Json(run_search(&state, user.id, &[cid], &q).await?))
}

#[cfg(test)]
mod tests {
    use super::scan;

    #[test]
    fn finds_mentions() {
        let (u, r, e) = scan("hi <@123> and <@!456>, <@&789> <@abc> <@12 @here");
        assert_eq!(u, vec![123, 456]);
        assert_eq!(r, vec![789]);
        assert!(e);
        let (u, r, e) = scan("no pings");
        assert!(u.is_empty() && r.is_empty() && !e);
    }
}
