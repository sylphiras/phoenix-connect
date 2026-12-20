//! Polls, forwarded messages, custom server emoji, and the mentions inbox.

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::channels::{target_for, visible_channel};
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, Mentions};
use crate::perms;
use crate::state::AppState;

// ---------- Polls ----------

pub const MAX_ANSWERS: usize = 10;
const MAX_QUESTION: usize = 300;
const MAX_ANSWER: usize = 55;
/// Longest a poll can run: 32 days, in hours.
const MAX_HOURS: i64 = 768;

#[derive(Deserialize)]
pub struct PollAnswerInput {
    text: String,
    emoji: Option<String>,
}

#[derive(Deserialize)]
pub struct PollInput {
    question: String,
    answers: Vec<PollAnswerInput>,
    /// How long the poll runs, in hours (1 to 768). Default 24.
    duration: Option<i64>,
    #[serde(default)]
    allow_multiselect: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct StoredAnswer {
    id: u8,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    emoji: Option<String>,
}

/// A poll that passed the checks, ready to be stored with its message.
pub struct NewPoll {
    question: String,
    answers: Vec<StoredAnswer>,
    expires_at: DateTime<Utc>,
    multi: bool,
}

pub fn check_poll(p: PollInput) -> ApiResult<NewPoll> {
    let question = p.question.trim().to_owned();
    if question.is_empty() || question.chars().count() > MAX_QUESTION {
        return Err(ApiError::bad(format!(
            "A poll needs a question of up to {MAX_QUESTION} characters."
        )));
    }
    let answers: Vec<StoredAnswer> = p
        .answers
        .into_iter()
        .filter(|a| !a.text.trim().is_empty())
        .enumerate()
        .map(|(i, a)| StoredAnswer {
            id: i as u8 + 1,
            text: a.text.trim().to_owned(),
            emoji: a
                .emoji
                .filter(|e| !e.is_empty() && e.chars().count() <= 64),
        })
        .collect();
    if answers.len() < 2 || answers.len() > MAX_ANSWERS {
        return Err(ApiError::bad(format!(
            "A poll needs 2 to {MAX_ANSWERS} answers."
        )));
    }
    if answers.iter().any(|a| a.text.chars().count() > MAX_ANSWER) {
        return Err(ApiError::bad(format!(
            "Poll answers can be up to {MAX_ANSWER} characters."
        )));
    }
    let hours = p.duration.unwrap_or(24);
    if !(1..=MAX_HOURS).contains(&hours) {
        return Err(ApiError::bad("Polls can run from 1 hour to 32 days."));
    }
    Ok(NewPoll {
        question,
        answers,
        expires_at: Utc::now() + Duration::hours(hours),
        multi: p.allow_multiselect,
    })
}

pub async fn store_poll(state: &AppState, message_id: u64, p: &NewPoll) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO polls (message_id, question, answers, allow_multiselect, expires_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(message_id)
    .bind(&p.question)
    .bind(serde_json::to_string(&p.answers).unwrap())
    .bind(p.multi)
    .bind(p.expires_at)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn counts(state: &AppState, message_id: u64) -> ApiResult<(Vec<(u8, i64)>, i64)> {
    let rows: Vec<(u8, i64)> = sqlx::query_as(
        "SELECT answer_id, COUNT(*) FROM poll_votes WHERE message_id = ? GROUP BY answer_id",
    )
    .bind(message_id)
    .fetch_all(&state.db)
    .await?;
    let (voters,): (i64,) =
        sqlx::query_as("SELECT COUNT(DISTINCT user_id) FROM poll_votes WHERE message_id = ?")
            .bind(message_id)
            .fetch_one(&state.db)
            .await?;
    Ok((rows, voters))
}

/// The poll on a message as a viewer sees it, or None when the message has no poll.
pub async fn poll_payload(state: &AppState, message_id: u64, viewer: u64) -> ApiResult<Option<Value>> {
    let row: Option<(String, String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT question, answers, allow_multiselect, expires_at FROM polls WHERE message_id = ?",
    )
    .bind(message_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((question, answers, multi, expires_at)) = row else {
        return Ok(None);
    };
    let answers: Vec<StoredAnswer> = serde_json::from_str(&answers).unwrap_or_default();
    let (counts, voters) = counts(state, message_id).await?;
    let mine: Vec<(u8,)> =
        sqlx::query_as("SELECT answer_id FROM poll_votes WHERE message_id = ? AND user_id = ?")
            .bind(message_id)
            .bind(viewer)
            .fetch_all(&state.db)
            .await?;
    let answers: Vec<Value> = answers
        .into_iter()
        .map(|a| {
            json!({
                "id": a.id,
                "text": a.text,
                "emoji": a.emoji,
                "count": counts.iter().find(|c| c.0 == a.id).map(|c| c.1).unwrap_or(0),
                "me": mine.iter().any(|m| m.0 == a.id),
            })
        })
        .collect();
    Ok(Some(json!({
        "question": question,
        "answers": answers,
        "allow_multiselect": multi,
        "expires_at": expires_at,
        "total": voters,
    })))
}

#[derive(Deserialize)]
pub struct Vote {
    answer_ids: Vec<u8>,
}

/// PUT /channels/{c}/polls/{m}/answers/@me: set (or clear, with an empty list) your vote.
pub async fn vote(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
    Json(body): Json<Vote>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "vote here")?;
    if let Some(sid) = ch.server_id {
        crate::routes::moderation::check_can_talk(&state, sid, user.id).await?;
    }
    models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    let row: Option<(String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT answers, allow_multiselect, expires_at FROM polls WHERE message_id = ?",
    )
    .bind(mid)
    .fetch_optional(&state.db)
    .await?;
    let Some((answers, multi, expires_at)) = row else {
        return Err(ApiError::NotFound("Poll"));
    };
    if expires_at <= Utc::now() {
        return Err(ApiError::bad("This poll has ended."));
    }
    let answers: Vec<StoredAnswer> = serde_json::from_str(&answers).unwrap_or_default();
    let mut ids = body.answer_ids;
    ids.sort_unstable();
    ids.dedup();
    if !multi && ids.len() > 1 {
        return Err(ApiError::bad("You can pick one answer in this poll."));
    }
    if ids.iter().any(|i| !answers.iter().any(|a| a.id == *i)) {
        return Err(ApiError::bad("That answer isn't in this poll."));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM poll_votes WHERE message_id = ? AND user_id = ?")
        .bind(mid)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    for a in &ids {
        sqlx::query("INSERT INTO poll_votes (message_id, user_id, answer_id) VALUES (?, ?, ?)")
            .bind(mid)
            .bind(user.id)
            .bind(a)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let (counts, total) = counts(&state, mid).await?;
    let payload = json!({
        "channel_id": cid.to_string(),
        "message_id": mid.to_string(),
        "user_id": user.id.to_string(),
        "answer_ids": ids,
        "counts": counts.iter().map(|(a, c)| json!({ "id": a, "count": c })).collect::<Vec<_>>(),
        "total": total,
    });
    state
        .gateway
        .dispatch(target_for(&state, &ch).await?, "MESSAGE_POLL_VOTE", &payload);
    Ok(Json(payload))
}

/// POST /channels/{c}/polls/{m}/expire: end a poll early (its author, or someone who manages messages).
pub async fn end_poll(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if msg.author_id != user.id {
        perms::require(p, perms::MANAGE_MESSAGES, "end other people's polls")?;
    }
    let now = Utc::now();
    let done = sqlx::query("UPDATE polls SET expires_at = ? WHERE message_id = ? AND expires_at > ?")
        .bind(now)
        .bind(mid)
        .bind(now)
        .execute(&state.db)
        .await?
        .rows_affected();
    if done == 0 {
        return Err(ApiError::bad("This poll has already ended."));
    }
    let payload = json!({ "channel_id": cid.to_string(), "message_id": mid.to_string(), "expires_at": now });
    state
        .gateway
        .dispatch(target_for(&state, &ch).await?, "MESSAGE_POLL_END", &payload);
    Ok(Json(payload))
}

// ---------- Forwarding ----------

#[derive(Deserialize)]
pub struct ForwardInput {
    channel_id: String,
    message_id: String,
}

/// Check you can read the message you're forwarding, and take a snapshot of it.
pub async fn forward_snapshot(state: &AppState, user: u64, f: &ForwardInput) -> ApiResult<String> {
    let (cid, mid) = (id(&f.channel_id)?, id(&f.message_id)?);
    let (ch, p) = visible_channel(state, cid, user).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "read this message")?;
    let m = models::load_message(state, cid, mid, user)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if m.e2ee_json.is_some() {
        return Err(ApiError::bad("End-to-end encrypted messages can't be forwarded."));
    }
    // Forwarding a forward passes the original along.
    if let Some(inner) = &m.forward_json {
        return Ok(inner.clone());
    }
    let poll = poll_payload(state, mid, user).await?;
    let author = m.author.as_ref().map(|a| {
        json!({ "id": a.id.to_string(), "username": a.username, "display_name": a.display_name, "avatar_url": a.avatar_url })
    });
    let snap = json!({
        "message_id": mid.to_string(),
        "channel_id": cid.to_string(),
        "server_id": ch.server_id.map(|s| s.to_string()),
        "channel_name": ch.name,
        "content": m.content,
        "author": author,
        "attachments": m.attachments,
        "embeds": m.embeds,
        "poll_question": poll.map(|p| p["question"].clone()),
        "created_at": m.created_at,
    });
    Ok(snap.to_string())
}

// ---------- Custom emoji ----------

pub const MAX_EMOJIS: i64 = 250;

#[derive(Serialize, sqlx::FromRow)]
pub struct Emoji {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::as_string")]
    pub server_id: u64,
    pub name: String,
    pub url: String,
    pub animated: bool,
    #[serde(with = "crate::ids::opt_string")]
    pub creator_id: Option<u64>,
}

const EMOJI_COLS: &str = "id, server_id, name, url, animated, creator_id";

pub async fn load_emojis(db: &sqlx::MySqlPool, server_id: u64) -> ApiResult<Vec<Emoji>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {EMOJI_COLS} FROM emojis WHERE server_id = ? ORDER BY name"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

fn valid_name(n: &str) -> bool {
    (2..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

async fn emojis_changed(state: &AppState, sid: u64) -> ApiResult<()> {
    let list = load_emojis(&state.db, sid).await?;
    state.gateway.dispatch(
        Target::Server(sid),
        "SERVER_EMOJIS_UPDATE",
        json!({ "server_id": sid.to_string(), "emojis": list }),
    );
    Ok(())
}

async fn require_member(state: &AppState, sid: u64, user: u64) -> ApiResult<u64> {
    perms::server_perms(&state.db, sid, user)
        .await?
        .ok_or(ApiError::NotFound("Server"))
}

pub async fn list_emojis(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Emoji>>> {
    let sid = id(&server_id)?;
    require_member(&state, sid, user.id).await?;
    Ok(Json(load_emojis(&state.db, sid).await?))
}

#[derive(Deserialize)]
pub struct NewEmoji {
    name: String,
    /// A URL from POST /media.
    url: String,
}

pub async fn create_emoji(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<NewEmoji>,
) -> ApiResult<Json<Emoji>> {
    let sid = id(&server_id)?;
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage emoji")?;
    let name = body.name.trim().replace([' ', '-'], "_");
    if !valid_name(&name) {
        return Err(ApiError::bad(
            "Emoji names are 2 to 32 letters, numbers, or underscores.",
        ));
    }
    // The image must be one you uploaded here: /api/v1/attachments/{id}/{name}?sig=…
    let aid = body
        .url
        .strip_prefix("/api/v1/attachments/")
        .and_then(|r| r.split('/').next())
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| ApiError::bad("Upload the emoji image first."))?;
    let att: Option<(String, u64)> = sqlx::query_as(
        "SELECT content_type, size FROM attachments WHERE id = ? AND uploader_id = ?",
    )
    .bind(aid)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    let Some((content_type, size)) = att else {
        return Err(ApiError::bad("Upload the emoji image first."));
    };
    if !content_type.starts_with("image/") || size > 512 * 1024 {
        return Err(ApiError::bad("Emoji must be an image up to 512 KB."));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM emojis WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    let max = crate::flares::perks_for(&state, sid).await.emoji.min(MAX_EMOJIS);
    if count >= max {
        return Err(ApiError::bad(format!(
            "This server can have up to {max} emoji. Flares unlock more (up to {MAX_EMOJIS})."
        )));
    }
    let taken: Option<(u64,)> = sqlx::query_as("SELECT id FROM emojis WHERE server_id = ? AND name = ?")
        .bind(sid)
        .bind(&name)
        .fetch_optional(&state.db)
        .await?;
    if taken.is_some() {
        return Err(ApiError::bad(format!("There's already an emoji called :{name}:.")));
    }
    let eid = state.id();
    let animated = content_type == "image/gif";
    sqlx::query("INSERT INTO emojis (id, server_id, name, url, animated, creator_id) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(eid)
        .bind(sid)
        .bind(&name)
        .bind(&body.url)
        .bind(animated)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, sid, Some(user.id), "emoji_create", Some(eid), None, json!({ "name": name })).await;
    emojis_changed(&state, sid).await?;
    Ok(Json(Emoji { id: eid, server_id: sid, name, url: body.url, animated, creator_id: Some(user.id) }))
}

#[derive(Deserialize)]
pub struct RenameEmoji {
    name: String,
}

pub async fn rename_emoji(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, emoji_id)): Path<(String, String)>,
    Json(body): Json<RenameEmoji>,
) -> ApiResult<Json<Value>> {
    let (sid, eid) = (id(&server_id)?, id(&emoji_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage emoji")?;
    let name = body.name.trim().replace([' ', '-'], "_");
    if !valid_name(&name) {
        return Err(ApiError::bad(
            "Emoji names are 2 to 32 letters, numbers, or underscores.",
        ));
    }
    let res = sqlx::query("UPDATE emojis SET name = ? WHERE id = ? AND server_id = ?")
        .bind(&name)
        .bind(eid)
        .bind(sid)
        .execute(&state.db)
        .await;
    match res {
        Ok(r) if r.rows_affected() == 0 => {
            let exists: Option<(u64,)> = sqlx::query_as("SELECT id FROM emojis WHERE id = ? AND server_id = ?")
                .bind(eid)
                .bind(sid)
                .fetch_optional(&state.db)
                .await?;
            if exists.is_none() {
                return Err(ApiError::NotFound("Emoji"));
            }
        }
        Ok(_) => {}
        Err(_) => return Err(ApiError::bad(format!("There's already an emoji called :{name}:."))),
    }
    crate::audit::log(&state, sid, Some(user.id), "emoji_update", Some(eid), None, json!({ "name": name })).await;
    emojis_changed(&state, sid).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_emoji(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, emoji_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let (sid, eid) = (id(&server_id)?, id(&emoji_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage emoji")?;
    let gone = sqlx::query("DELETE FROM emojis WHERE id = ? AND server_id = ?")
        .bind(eid)
        .bind(sid)
        .execute(&state.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound("Emoji"));
    }
    crate::audit::log(&state, sid, Some(user.id), "emoji_delete", Some(eid), None, Value::Null).await;
    emojis_changed(&state, sid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /emojis/{id}: the image for a custom emoji. Public, so emoji show up anywhere they're used.
pub async fn emoji_image(
    State(state): State<AppState>,
    Path(emoji_id): Path<String>,
) -> ApiResult<Response> {
    let eid = id(emoji_id.trim_end_matches(".png").trim_end_matches(".gif"))?;
    let row: Option<(String,)> = sqlx::query_as("SELECT url FROM emojis WHERE id = ?")
        .bind(eid)
        .fetch_optional(&state.db)
        .await?;
    let Some((url,)) = row else {
        return Err(ApiError::NotFound("Emoji"));
    };
    Ok((
        StatusCode::FOUND,
        [(header::LOCATION, url), (header::CACHE_CONTROL, "public, max-age=3600".to_owned())],
    )
        .into_response())
}

/// Whether a custom reaction (`name:id`) names an emoji that exists.
pub async fn custom_emoji_exists(state: &AppState, emoji: &str) -> ApiResult<bool> {
    let Some((name, eid)) = emoji.rsplit_once(':') else {
        return Ok(true);
    };
    let Ok(eid) = eid.parse::<u64>() else {
        return Ok(false);
    };
    let row: Option<(u64,)> = sqlx::query_as("SELECT id FROM emojis WHERE id = ? AND name = ?")
        .bind(eid)
        .bind(name)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.is_some())
}

// ---------- Mentions inbox ----------

#[derive(Deserialize)]
pub struct InboxQuery {
    before: Option<String>,
    /// Include @everyone, @here, and role mentions (default true).
    everyone: Option<bool>,
    server_id: Option<String>,
}

/// GET /users/@me/mentions: recent messages that mention you, newest first (25 a page).
pub async fn mentions_inbox(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<InboxQuery>,
) -> ApiResult<Json<Vec<models::Message>>> {
    let before = q.before.as_deref().map(id).transpose()?.unwrap_or(u64::MAX);
    let only_server = q.server_id.as_deref().map(id).transpose()?;
    let wide = q.everyone.unwrap_or(true);
    let my_roles: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT mr.server_id, mr.role_id FROM member_roles mr WHERE mr.user_id = ?",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let mut out: Vec<models::Message> = Vec::new();
    let mut cursor = before;
    let mut perms_cache: std::collections::HashMap<u64, u64> = Default::default();
    for _ in 0..10 {
        let rows: Vec<(u64, u64, Option<u64>, String)> = sqlx::query_as(
            "SELECT m.id, m.channel_id, c.server_id, m.mentions FROM messages m JOIN channels c ON c.id = m.channel_id \
             WHERE m.mentions IS NOT NULL AND m.id < ? AND m.author_id <> ? AND ( \
               c.server_id IN (SELECT server_id FROM members WHERE user_id = ?) OR \
               c.id IN (SELECT channel_id FROM channel_recipients WHERE user_id = ?) ) \
             ORDER BY m.id DESC LIMIT 200",
        )
        .bind(cursor)
        .bind(user.id)
        .bind(user.id)
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
        if rows.is_empty() {
            break;
        }
        cursor = rows.last().unwrap().0;
        for (mid, cid, sid, raw) in rows {
            if only_server.is_some() && sid != only_server {
                continue;
            }
            let m: Mentions = serde_json::from_str(&raw).unwrap_or_default();
            let hit = m.users.contains(&user.id)
                || (wide
                    && (m.everyone
                        || m.roles.iter().any(|r| {
                            my_roles.iter().any(|(s, mr)| Some(*s) == sid && mr == r)
                        })));
            if !hit {
                continue;
            }
            let p = match perms_cache.get(&cid) {
                Some(p) => *p,
                None => {
                    let p = perms::channel_perms(&state.db, cid, user.id).await?;
                    perms_cache.insert(cid, p);
                    p
                }
            };
            if p & perms::VIEW_CHANNEL == 0 || p & perms::READ_MESSAGE_HISTORY == 0 {
                continue;
            }
            if let Some(mut msg) = models::load_message(&state, cid, mid, user.id).await? {
                msg.server_id = sid.map(|s| s.to_string());
                out.push(msg);
            }
            if out.len() >= 25 {
                return Ok(Json(out));
            }
        }
    }
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_polls() {
        let p = |answers: &[&str], duration| PollInput {
            question: "Pizza?".into(),
            answers: answers
                .iter()
                .map(|a| PollAnswerInput { text: a.to_string(), emoji: None })
                .collect(),
            duration,
            allow_multiselect: false,
        };
        assert!(check_poll(p(&["Yes", "No"], None)).is_ok());
        assert!(check_poll(p(&["Only one"], None)).is_err());
        assert!(check_poll(p(&["Yes", "  ", ""], None)).is_err());
        assert!(check_poll(p(&["Yes", "No"], Some(0))).is_err());
        assert!(check_poll(p(&["Yes", "No"], Some(769))).is_err());
        let ok = check_poll(p(&["A", "", "B"], Some(1))).unwrap();
        assert_eq!(ok.answers.iter().map(|a| a.id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(valid_name("party_parrot") && !valid_name("a") && !valid_name("bad-name"));
    }
}
