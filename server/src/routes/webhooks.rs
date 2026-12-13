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
struct Row {
    id: u64,
    server_id: u64,
    channel_id: u64,
    name: String,
    avatar_url: Option<String>,
    token: String,
    creator_id: u64,
    /// Set for a channel-follower webhook: the announcement channel it copies posts from.
    source_channel_id: Option<u64>,
}

const COLS: &str = "id, server_id, channel_id, name, avatar_url, token, creator_id, source_channel_id";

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
    /// For followers (type 2): the announcement channel and its server.
    #[serde(skip_serializing_if = "Option::is_none")]
    source_channel: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_guild: Option<serde_json::Value>,
}

async fn to_json(state: &AppState, r: Row, with_token: bool) -> ApiResult<Webhook> {
    let follower = r.source_channel_id.is_some();
    // Followers can't be posted to, so their token stays hidden.
    let with_token = with_token && !follower;
    let (mut source_channel, mut source_guild) = (None, None);
    if let Some(src) = r.source_channel_id {
        if let Some(c) = models::load_channel(&state.db, src).await? {
            source_channel = Some(json!({ "id": c.id.to_string(), "name": c.name }));
            if let Some(s) = match c.server_id {
                Some(sid) => models::load_server(&state.db, sid).await?,
                None => None,
            } {
                source_guild = Some(json!({ "id": s.id.to_string(), "name": s.name, "icon_url": s.icon_url }));
            }
        }
    }
    Ok(Webhook {
        source_channel,
        source_guild,
        id: r.id.to_string(),
        kind: if follower { 2 } else { 1 },
        guild_id: r.server_id.to_string(),
        channel_id: r.channel_id.to_string(),
        name: r.name,
        avatar_url: r.avatar_url,
        url: with_token.then(|| format!("/api/v1/webhooks/{}/{}", r.id, r.token)),
        token: with_token.then_some(r.token),
        user: if with_token || follower { models::load_user(&state.db, r.creator_id).await? } else { None },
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

async fn by_token(state: &AppState, wid: &str, token: &str) -> ApiResult<Row> {
    let r = load(state, id(wid)?).await?;
    // Compare in constant time so the token can't be guessed byte by byte.
    let (a, b) = (r.token.as_bytes(), token.as_bytes());
    if a.len() != b.len() || a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) != 0 {
        return Err(ApiError::NotFound("Webhook"));
    }
    if r.source_channel_id.is_some() {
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
struct InEmbed {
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

fn web_url(u: Option<String>) -> Option<String> {
    u.filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 2048)
}

fn cut(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| s.chars().take(max).collect::<String>()).filter(|s| !s.trim().is_empty())
}

fn convert(e: InEmbed) -> Embed {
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
    Json(body): Json<ExecuteBody>,
) -> ApiResult<Response> {
    let w = by_token(&state, &wid, &token).await?;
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

// ---------- Announcement channel following ----------

/// Message flags, as in Discord.
pub const FLAG_CROSSPOSTED: u32 = 1;
pub const FLAG_IS_CROSSPOST: u32 = 2;

#[derive(Deserialize)]
pub struct Follow {
    webhook_channel_id: String,
}

/// POST /channels/{id}/followers: copy this announcement channel's published posts into a
/// channel of another (or the same) server you manage.
pub async fn follow(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<Follow>,
) -> ApiResult<Json<Webhook>> {
    let src_id = id(&channel_id)?;
    let (src, _) = visible_channel(&state, src_id, user.id).await?;
    if src.kind != channel_type::ANNOUNCEMENT {
        return Err(ApiError::bad("Only announcement channels can be followed."));
    }
    let target_id = id(&body.webhook_channel_id)?;
    if target_id == src_id {
        return Err(ApiError::bad("A channel can't follow itself."));
    }
    let target = managed_channel(&state, target_id, user.id).await?;
    if !matches!(target.kind, channel_type::TEXT | channel_type::ANNOUNCEMENT) {
        return Err(ApiError::bad("Pick a text channel to post into."));
    }
    let existing: Option<Row> = sqlx::query_as(&format!(
        "SELECT {COLS} FROM webhooks WHERE channel_id = ? AND source_channel_id = ?"
    ))
    .bind(target_id)
    .bind(src_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some(r) = existing {
        return Ok(Json(to_json(&state, r, false).await?));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM webhooks WHERE channel_id = ?")
        .bind(target_id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_PER_CHANNEL {
        return Err(ApiError::bad(format!("A channel can have up to {MAX_PER_CHANNEL} webhooks.")));
    }
    let src_server = models::load_server(&state.db, src.server_id.unwrap_or(0))
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    let name: String = format!("{} #{}", src_server.name, src.name.as_deref().unwrap_or("announcements")).chars().take(80).collect();
    let sid = target.server_id.unwrap();
    let wid = state.id();
    sqlx::query("INSERT INTO webhooks (id, server_id, channel_id, name, avatar_url, token, creator_id, source_channel_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(wid)
        .bind(sid)
        .bind(target_id)
        .bind(&name)
        .bind(&src_server.icon_url)
        .bind(new_token())
        .bind(user.id)
        .bind(src_id)
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, sid, Some(user.id), "channel_follow", Some(wid), None, json!({ "name": name, "channel_id": target_id.to_string() })).await;
    changed(&state, sid, target_id).await;
    Ok(Json(to_json(&state, load(&state, wid).await?, false).await?))
}

/// POST /channels/{c}/messages/{m}/crosspost: publish an announcement to every following channel.
pub async fn crosspost(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<models::Message>> {
    let cid = id(&channel_id)?;
    let mid = id(&message_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    if ch.kind != channel_type::ANNOUNCEMENT {
        return Err(ApiError::bad("Only posts in announcement channels can be published."));
    }
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    let own = msg.author_id == user.id && msg.webhook_id.is_none();
    if own {
        perms::require(p, perms::SEND_MESSAGES, "publish posts")?;
    } else {
        perms::require(p, perms::MANAGE_MESSAGES, "publish other people's posts")?;
    }
    if msg.flags & FLAG_CROSSPOSTED != 0 {
        return Err(ApiError::bad("This post was already published."));
    }
    if msg.flags & FLAG_IS_CROSSPOST != 0 {
        return Err(ApiError::bad("This post came from another server."));
    }
    sqlx::query("UPDATE messages SET flags = flags | ? WHERE id = ?")
        .bind(FLAG_CROSSPOSTED)
        .bind(mid)
        .execute(&state.db)
        .await?;
    let mut updated = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    updated.server_id = ch.server_id.map(|s| s.to_string());
    let target = target_for(&state, &ch).await?;
    state.gateway.dispatch(target, "MESSAGE_UPDATE", &updated);

    // Copy it out. Files are linked, since followers can't see this channel.
    let mut content = msg.content.clone();
    for a in &msg.attachments {
        if !content.is_empty() {
            content.push('\n');
        }
        content.push_str(&a.url);
    }
    let embeds_json = msg.embeds_json.clone();
    let followers: Vec<Row> = sqlx::query_as(&format!("SELECT {COLS} FROM webhooks WHERE source_channel_id = ?"))
        .bind(cid)
        .fetch_all(&state.db)
        .await?;
    for w in followers {
        let Some(dest) = models::load_channel(&state.db, w.channel_id).await? else { continue };
        let copy = state.id();
        sqlx::query(
            "INSERT INTO messages (id, channel_id, author_id, content, embeds, flags, webhook_id, webhook_author) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(copy)
        .bind(dest.id)
        .bind(w.creator_id)
        .bind(&content)
        .bind(&embeds_json)
        .bind(FLAG_IS_CROSSPOST)
        .bind(w.id)
        .bind(json!({ "name": w.name, "avatar_url": w.avatar_url }).to_string())
        .execute(&state.db)
        .await?;
        sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?")
            .bind(copy)
            .bind(dest.id)
            .execute(&state.db)
            .await?;
        if let Some(mut m) = models::load_message(&state, dest.id, copy, 0).await? {
            m.server_id = dest.server_id.map(|s| s.to_string());
            let t = target_for(&state, &dest).await?;
            state.gateway.dispatch(t, "MESSAGE_CREATE", &m);
        }
        super::reading::after_send(state.clone(), dest, copy, w.creator_id, Default::default());
    }
    Ok(Json(updated))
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
