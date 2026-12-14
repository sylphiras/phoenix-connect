//! Channel webhooks: a URL other apps can post messages to, in the same JSON format Discord
//! webhooks use, so existing tools (GitHub, CI, RSS bots, ...) work by swapping the URL.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::channels::{target_for, visible_channel};
use super::id;
use crate::auth::AuthUser;
use crate::embeds::{Embed, EmbedField};
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type};
use crate::perms;
use crate::state::AppState;

const MAX_PER_CHANNEL: i64 = 15;
const MAX_EMBEDS: usize = 10;

#[derive(sqlx::FromRow)]
pub struct Row {
    pub id: u64,
    pub server_id: u64,
    pub channel_id: u64,
    pub name: String,
    pub avatar_url: Option<String>,
    pub token: String,
    pub creator_id: u64,
}

pub const COLS: &str = "id, server_id, channel_id, name, avatar_url, token, creator_id";

#[derive(Serialize)]
pub struct Webhook {
    id: String,
    /// 1 incoming, as in Discord.
    #[serde(rename = "type")]
    kind: u8,
    guild_id: String,
    channel_id: String,
    name: String,
    avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    /// The path to post to, when you can see the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<models::User>,
}

async fn to_json(state: &AppState, r: Row, with_token: bool) -> ApiResult<Webhook> {
    Ok(Webhook {
        id: r.id.to_string(),
        kind: 1,
        guild_id: r.server_id.to_string(),
        channel_id: r.channel_id.to_string(),
        name: r.name,
        avatar_url: r.avatar_url,
        url: with_token.then(|| format!("/api/v1/webhooks/{}/{}", r.id, r.token)),
        token: with_token.then_some(r.token),
        user: if with_token { models::load_user(&state.db, r.creator_id).await? } else { None },
    })
}

fn new_token() -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

fn clean_name(n: &str) -> ApiResult<String> {
    let n = n.trim();
    let len = n.chars().count();
    if !(1..=80).contains(&len) || n.chars().any(char::is_control) {
        return Err(ApiError::bad("Webhook names are 1 to 80 characters."));
    }
    if n.to_lowercase().contains("clyde") || n.eq_ignore_ascii_case("everyone") || n.eq_ignore_ascii_case("here") {
        return Err(ApiError::bad("Pick a different name for this webhook."));
    }
    Ok(n.to_owned())
}

/// Avatars must be images uploaded here (POST /media).
fn clean_avatar(a: Option<&str>) -> ApiResult<Option<String>> {
    match a.map(str::trim).filter(|a| !a.is_empty()) {
        None => Ok(None),
        Some(a) if a.starts_with("/api/v1/attachments/") && a.len() <= 255 => Ok(Some(a.to_owned())),
        Some(_) => Err(ApiError::bad("Upload the avatar image first.")),
    }
}

async fn changed(state: &AppState, sid: u64, cid: u64) {
    state.gateway.dispatch(
        Target::Server(sid),
        "WEBHOOKS_UPDATE",
        json!({ "guild_id": sid.to_string(), "channel_id": cid.to_string() }),
    );
}

/// The channel, if you can manage its webhooks.
async fn managed_channel(state: &AppState, cid: u64, user: u64) -> ApiResult<models::Channel> {
    let (ch, p) = visible_channel(state, cid, user).await?;
    if ch.server_id.is_none() {
        return Err(ApiError::bad("Webhooks are for server channels."));
    }
    perms::require(p, perms::MANAGE_WEBHOOKS, "manage webhooks")?;
    Ok(ch)
}

pub async fn list_channel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Vec<Webhook>>> {
    let cid = id(&channel_id)?;
    managed_channel(&state, cid, user.id).await?;
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLS} FROM webhooks WHERE channel_id = ? ORDER BY id"))
        .bind(cid)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for r in rows {
        out.push(to_json(&state, r, true).await?);
    }
    Ok(Json(out))
}

pub async fn list_server(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Webhook>>> {
    let sid = id(&server_id)?;
    let p = perms::server_perms(&state.db, sid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_WEBHOOKS, "manage webhooks")?;
    let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLS} FROM webhooks WHERE server_id = ? ORDER BY id"))
        .bind(sid)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for r in rows {
        out.push(to_json(&state, r, true).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct NewWebhook {
    name: String,
    avatar_url: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<NewWebhook>,
) -> ApiResult<Json<Webhook>> {
    let cid = id(&channel_id)?;
    let ch = managed_channel(&state, cid, user.id).await?;
    if !matches!(ch.kind, channel_type::TEXT | channel_type::ANNOUNCEMENT) {
        return Err(ApiError::bad("Webhooks can post in text and announcement channels."));
    }
    let name = clean_name(&body.name)?;
    let avatar = clean_avatar(body.avatar_url.as_deref())?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM webhooks WHERE channel_id = ?")
        .bind(cid)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_PER_CHANNEL {
        return Err(ApiError::bad(format!("A channel can have up to {MAX_PER_CHANNEL} webhooks.")));
    }
    let sid = ch.server_id.unwrap();
    let wid = state.id();
    sqlx::query("INSERT INTO webhooks (id, server_id, channel_id, name, avatar_url, token, creator_id) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(wid)
        .bind(sid)
        .bind(cid)
        .bind(&name)
        .bind(&avatar)
        .bind(new_token())
        .bind(user.id)
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, sid, Some(user.id), "webhook_create", Some(wid), None, json!({ "name": name, "channel_id": cid.to_string() })).await;
    changed(&state, sid, cid).await;
    let r: Row = sqlx::query_as(&format!("SELECT {COLS} FROM webhooks WHERE id = ?"))
        .bind(wid)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(to_json(&state, r, true).await?))
}

async fn load(state: &AppState, wid: u64) -> ApiResult<Row> {
    sqlx::query_as(&format!("SELECT {COLS} FROM webhooks WHERE id = ?"))
        .bind(wid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Webhook"))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(webhook_id): Path<String>) -> ApiResult<Json<Webhook>> {
    let r = load(&state, id(&webhook_id)?).await?;
    managed_channel(&state, r.channel_id, user.id).await?;
    Ok(Json(to_json(&state, r, true).await?))
}

#[derive(Deserialize)]
pub struct EditWebhook {
    name: Option<String>,
    #[serde(default, deserialize_with = "models::double_option")]
    avatar_url: Option<Option<String>>,
    channel_id: Option<String>,
    /// Make a new URL (the old one stops working).
    #[serde(default)]
    reset_token: bool,
}

pub async fn edit(
    State(state): State<AppState>,
    user: AuthUser,
    Path(webhook_id): Path<String>,
    Json(body): Json<EditWebhook>,
) -> ApiResult<Json<Webhook>> {
    let wid = id(&webhook_id)?;
    let r = load(&state, wid).await?;
    managed_channel(&state, r.channel_id, user.id).await?;
    let name = match &body.name {
        Some(n) => clean_name(n)?,
        None => r.name.clone(),
    };
    let avatar = match &body.avatar_url {
        Some(a) => clean_avatar(a.as_deref())?,
        None => r.avatar_url.clone(),
    };
    let channel = match body.channel_id.as_deref() {
        Some(c) => {
            let cid = id(c)?;
            let ch = managed_channel(&state, cid, user.id).await?;
            if ch.server_id != Some(r.server_id) || !matches!(ch.kind, channel_type::TEXT | channel_type::ANNOUNCEMENT) {
                return Err(ApiError::bad("Pick a text channel in this server."));
            }
            cid
        }
        None => r.channel_id,
    };
    let token = if body.reset_token { new_token() } else { r.token.clone() };
    sqlx::query("UPDATE webhooks SET name = ?, avatar_url = ?, channel_id = ?, token = ? WHERE id = ?")
        .bind(&name)
        .bind(&avatar)
        .bind(channel)
        .bind(&token)
        .bind(wid)
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, r.server_id, Some(user.id), "webhook_update", Some(wid), None, json!({ "name": name })).await;
    changed(&state, r.server_id, channel).await;
    Ok(Json(to_json(&state, load(&state, wid).await?, true).await?))
}

pub async fn remove(State(state): State<AppState>, user: AuthUser, Path(webhook_id): Path<String>) -> ApiResult<StatusCode> {
    let wid = id(&webhook_id)?;
    let r = load(&state, wid).await?;
    managed_channel(&state, r.channel_id, user.id).await?;
    sqlx::query("DELETE FROM webhooks WHERE id = ?").bind(wid).execute(&state.db).await?;
    crate::audit::log(&state, r.server_id, Some(user.id), "webhook_delete", Some(wid), None, json!({ "name": r.name })).await;
    changed(&state, r.server_id, r.channel_id).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn by_token(state: &AppState, wid: &str, token: &str) -> ApiResult<Row> {
    let r = load(state, id(wid)?).await?;
    // Compare in constant time so the token can't be guessed byte by byte.
    let (a, b) = (r.token.as_bytes(), token.as_bytes());
    if a.len() != b.len() || a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) != 0 {
        return Err(ApiError::NotFound("Webhook"));
    }
    Ok(r)
}

/// GET /webhooks/{id}/{token}: the webhook, without its creator (no login needed).
pub async fn get_with_token(State(state): State<AppState>, Path((wid, token)): Path<(String, String)>) -> ApiResult<Json<Webhook>> {
    let r = by_token(&state, &wid, &token).await?;
    let mut w = to_json(&state, r, false).await?;
    w.token = Some(token);
    Ok(Json(w))
}

// Discord's execute body. Unknown fields (tts, components, flags, ...) are ignored.
#[derive(Deserialize, Default)]
pub struct ExecuteBody {
    #[serde(default)]
    content: String,
    username: Option<String>,
    avatar_url: Option<String>,
    #[serde(default)]
    embeds: Vec<InEmbed>,
}

#[derive(Deserialize, Default)]
pub struct InEmbed {
    title: Option<String>,
    description: Option<String>,
    url: Option<String>,
    color: Option<u32>,
    timestamp: Option<String>,
    author: Option<InAuthor>,
    footer: Option<InFooter>,
    image: Option<InUrl>,
    thumbnail: Option<InUrl>,
    #[serde(default)]
    fields: Vec<EmbedField>,
}

#[derive(Deserialize, Default)]
struct InAuthor {
    name: String,
    url: Option<String>,
    icon_url: Option<String>,
}
#[derive(Deserialize, Default)]
struct InFooter {
    text: String,
    icon_url: Option<String>,
}
#[derive(Deserialize, Default)]
struct InUrl {
    url: String,
}

pub fn web_url(u: Option<String>) -> Option<String> {
    u.filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 2048)
}

fn cut(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| s.chars().take(max).collect::<String>()).filter(|s| !s.trim().is_empty())
}

pub fn convert(e: InEmbed) -> Embed {
    Embed {
        kind: "rich".into(),
        url: web_url(e.url).unwrap_or_default(),
        title: cut(e.title, 256),
        description: cut(e.description, 4096),
        site_name: None,
        color: e.color.map(|c| format!("#{:06x}", c & 0xffffff)),
        image: web_url(e.image.map(|i| i.url)),
        thumbnail: web_url(e.thumbnail.map(|i| i.url)),
        author_name: e.author.as_ref().and_then(|a| cut(Some(a.name.clone()), 256)),
        author_url: web_url(e.author.as_ref().and_then(|a| a.url.clone())),
        author_icon: web_url(e.author.and_then(|a| a.icon_url)),
        footer_text: e.footer.as_ref().and_then(|f| cut(Some(f.text.clone()), 2048)),
        footer_icon: web_url(e.footer.and_then(|f| f.icon_url)),
        fields: e
            .fields
            .into_iter()
            .take(25)
            .map(|f| EmbedField { name: f.name.chars().take(256).collect(), value: f.value.chars().take(1024).collect(), inline: f.inline })
            .collect(),
        timestamp: e.timestamp.filter(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok()),
        width: None,
        height: None,
    }
}

/// Five posts every two seconds per webhook, like Discord.
fn rate_ok(wid: u64) -> bool {
    static HITS: OnceLock<Mutex<HashMap<u64, Vec<Instant>>>> = OnceLock::new();
    let mut map = HITS.get_or_init(Default::default).lock().unwrap();
    let now = Instant::now();
    let hits = map.entry(wid).or_default();
    hits.retain(|t| now.duration_since(*t) < Duration::from_secs(2));
    if hits.len() >= 5 {
        return false;
    }
    hits.push(now);
    true
}

#[derive(Deserialize)]
pub struct ExecuteQuery {
    wait: Option<bool>,
}

/// POST /webhooks/{id}/{token}: post a message as the webhook. No login: the token is the key.
pub async fn execute(
    State(state): State<AppState>,
    Path((wid, token)): Path<(String, String)>,
    Query(q): Query<ExecuteQuery>,
    raw: axum::body::Bytes,
) -> ApiResult<Response> {
    let raw: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| ApiError::bad("Send a JSON body."))?;
    let w = match by_token(&state, &wid, &token).await {
        Ok(w) => w,
        // Not a channel webhook: maybe an app following up on an interaction (Discord's shape).
        Err(ApiError::NotFound(_)) => return super::interactions::followup(&state, &wid, &token, raw).await,
        Err(e) => return Err(e),
    };
    let body: ExecuteBody = serde_json::from_value(raw).map_err(|e| ApiError::bad(format!("Bad webhook body: {e}")))?;
    if !rate_ok(w.id) {
        return Err(ApiError::bad("You are being rate limited."));
    }
    let content = body.content.trim_end().to_owned();
    let max = state.cfg.limits.message_length.max(2000);
    if content.chars().count() > max {
        return Err(ApiError::bad(format!("Messages can be up to {max} characters.")));
    }
    if body.embeds.len() > MAX_EMBEDS {
        return Err(ApiError::bad("Up to 10 embeds per message."));
    }
    let embeds: Vec<Embed> = body.embeds.into_iter().map(convert).collect();
    if content.trim().is_empty() && embeds.is_empty() {
        return Err(ApiError::bad("Cannot send an empty message."));
    }
    let ch = models::load_channel(&state.db, w.channel_id)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    let name = match body.username.as_deref() {
        Some(n) if !n.trim().is_empty() => clean_name(n)?,
        _ => w.name.clone(),
    };
    // An avatar given with the post is fetched through the image proxy, so viewers' addresses stay private.
    let avatar = match web_url(body.avatar_url) {
        Some(u) => Some(crate::embeds::proxy_url(&state, &u)),
        None => w.avatar_url.clone(),
    };
    // Mentions follow what the webhook's creator could mention in this channel.
    let p = perms::channel_perms(&state.db, ch.id, w.creator_id).await?;
    let mentions = super::reading::parse(&state, &ch, p, w.creator_id, &content, None).await?;
    let mentions_json = (!super::reading::is_empty(&mentions)).then(|| serde_json::to_string(&mentions).unwrap());
    let mid = state.id();
    let embeds_json = (!embeds.is_empty()).then(|| serde_json::to_string(&embeds).unwrap());
    sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, mentions, embeds, webhook_id, webhook_author) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(mid)
    .bind(ch.id)
    .bind(w.creator_id)
    .bind(&content)
    .bind(mentions_json)
    .bind(&embeds_json)
    .bind(w.id)
    .bind(json!({ "name": name, "avatar_url": avatar }).to_string())
    .execute(&state.db)
    .await?;
    sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?")
        .bind(mid)
        .bind(ch.id)
        .execute(&state.db)
        .await?;
    let mut msg = models::load_message(&state, ch.id, mid, 0)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    msg.server_id = ch.server_id.map(|s| s.to_string());
    let target = target_for(&state, &ch).await?;
    state.gateway.dispatch(target.clone(), "MESSAGE_CREATE", &msg);
    if embeds_json.is_none() {
        crate::embeds::spawn_for_message(state.clone(), ch.id, mid, content, target);
    }
    super::reading::after_send(state.clone(), ch, mid, w.creator_id, mentions);
    Ok(if q.wait.unwrap_or(false) {
        Json(serde_json::to_value(&msg).unwrap()).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    })
}

/// DELETE /webhooks/{id}/{token}: delete the webhook with its own token.
pub async fn remove_with_token(State(state): State<AppState>, Path((wid, token)): Path<(String, String)>) -> ApiResult<StatusCode> {
    let w = by_token(&state, &wid, &token).await?;
    sqlx::query("DELETE FROM webhooks WHERE id = ?").bind(w.id).execute(&state.db).await?;
    crate::audit::log(&state, w.server_id, None, "webhook_delete", Some(w.id), None, json!({ "name": w.name })).await;
    changed(&state, w.server_id, w.channel_id).await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_discord_embeds() {
        let e: InEmbed = serde_json::from_value(json!({
            "title": "Build passed", "color": 0x2ecc71, "url": "javascript:alert(1)",
            "fields": [{ "name": "Branch", "value": "main", "inline": true }],
            "footer": { "text": "CI" }, "timestamp": "2026-01-02T03:04:05Z"
        }))
        .unwrap();
        let out = convert(e);
        assert_eq!(out.kind, "rich");
        assert_eq!(out.color.as_deref(), Some("#2ecc71"));
        assert_eq!(out.url, "", "only web links are kept");
        assert_eq!(out.fields.len(), 1);
        assert_eq!(out.footer_text.as_deref(), Some("CI"));
        assert!(out.timestamp.is_some());
        assert!(clean_name("GitHub").is_ok() && clean_name("  ").is_err() && clean_name("clyde bot").is_err());
        assert!(clean_avatar(Some("https://evil.example/x.png")).is_err());
        assert!((0..5).all(|_| rate_ok(7)) && !rate_ok(7));
    }
}
