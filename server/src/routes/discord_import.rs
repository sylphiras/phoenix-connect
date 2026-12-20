//! Bring a server over from Discord.
//!
//! Two ways in:
//! - A **server template** link (discord.new/…): roles, channels, categories, permissions and
//!   settings. No Discord account or bot needed.
//! - The **migration bot**: the owner makes a Discord bot, adds it to their old server, and pastes
//!   its token here. Phoenix then copies the structure plus the icon, emoji, and message history
//!   (with files), in the background. The token is only kept in memory while the copy runs.
//!
//! Copied messages show the original author's name and picture with an "Imported" tag. They are
//! posted under the importer's account, like webhook posts, so nobody needs an account yet and
//! nobody gets pinged.

use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models::{self, channel_type, ForumTag};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

const MAX_ROLES: usize = 250;
const MAX_CHANNELS: usize = 500;
const DEFAULT_HISTORY: u32 = 1000;
const MAX_HISTORY: u32 = 10_000;
const MAX_AVATARS: usize = 2000;
/// Discord permissions a bot needs to copy a server: View Channels and Read Message History.
const BOT_PERMISSIONS: u64 = perms::VIEW_CHANNEL | perms::READ_MESSAGE_HISTORY;

fn api_base(state: &AppState) -> String {
    let u = state.cfg.developers.discord_api_url.trim().trim_end_matches('/');
    if u.is_empty() { "https://discord.com/api/v10".into() } else { u.into() }
}

fn cdn_base(state: &AppState) -> String {
    let u = state.cfg.developers.discord_cdn_url.trim().trim_end_matches('/');
    if u.is_empty() { "https://cdn.discordapp.com".into() } else { u.into() }
}

// ---------------------------------------------------------------------------------------------
// Talking to Discord
// ---------------------------------------------------------------------------------------------

/// GET a Discord API path, waiting out rate limits. `token` is a bot token.
async fn discord_get(state: &AppState, path: &str, token: Option<&str>) -> ApiResult<Value> {
    let url = format!("{}{}", api_base(state), path);
    let mut headers = Vec::new();
    if let Some(t) = token {
        headers.push(("authorization", format!("Bot {t}")));
    }
    let allow_private = state.cfg.developers.allow_private_endpoints;
    for _ in 0..6 {
        let reply = crate::outbound::get(&url, &headers, allow_private, Duration::from_secs(20), 16 * 1024 * 1024)
            .await
            .map_err(|e| ApiError::bad(format!("Couldn't reach Discord: {e}")))?;
        let body: Value = serde_json::from_slice(&reply.body).unwrap_or(Value::Null);
        match reply.status {
            200..=299 => {
                // Stay inside the bucket instead of hitting 429s.
                let remaining = header_f64(&reply.headers, "x-ratelimit-remaining");
                if remaining == Some(0.0) {
                    let wait = header_f64(&reply.headers, "x-ratelimit-reset-after").unwrap_or(1.0);
                    tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.0, 60.0))).await;
                }
                return Ok(body);
            }
            429 => {
                let wait = body["retry_after"].as_f64().or_else(|| header_f64(&reply.headers, "retry-after")).unwrap_or(2.0);
                tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.1, 60.0))).await;
            }
            401 => return Err(ApiError::bad("Discord didn't accept that bot token. Copy it again from the Bot page of your Discord app.")),
            403 => return Err(ApiError::Forbidden("The bot can't see that. Check that it's in the server and has View Channels and Read Message History.".into())),
            404 => return Err(ApiError::bad("Discord couldn't find that. Check the link or the server.")),
            s => {
                let msg = body["message"].as_str().unwrap_or("unknown error");
                return Err(ApiError::bad(format!("Discord answered {s}: {msg}")));
            }
        }
    }
    Err(ApiError::bad("Discord kept asking us to slow down. Try again in a minute."))
}

fn header_f64(h: &reqwest::header::HeaderMap, name: &str) -> Option<f64> {
    h.get(name)?.to_str().ok()?.trim().parse().ok()
}

/// Download a file (emoji, icon, avatar, attachment). None when it's missing or too big.
async fn download(state: &AppState, url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let allow_private = state.cfg.developers.allow_private_endpoints;
    for _ in 0..3 {
        let r = crate::outbound::get(url, &[], allow_private, Duration::from_secs(60), max_bytes).await.ok()?;
        match r.status {
            200 => return Some(r.body),
            429 => {
                let wait = header_f64(&r.headers, "retry-after").unwrap_or(2.0);
                tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.1, 30.0))).await;
            }
            _ => return None,
        }
    }
    None
}

/// Download an image and keep it as server or profile media. Returns its URL.
async fn save_media(state: &AppState, user_id: u64, url: &str, name: &str) -> Option<String> {
    let bytes = download(state, url, 8 * 1024 * 1024).await?;
    let aid = super::attachments::store_bytes(state, user_id, 0, name, &bytes, None).await.ok()?;
    let att = models::load_attachments_by_ids(state, &[aid]).await.ok()?.pop()?;
    if !super::attachments::MEDIA_TYPES.contains(&att.content_type.as_str()) {
        super::attachments::delete_files(state, &[aid]).await;
        return None;
    }
    sqlx::query("UPDATE attachments SET message_id = 0 WHERE id = ?").bind(aid).execute(&state.db).await.ok()?;
    Some(att.url)
}

fn image_ext(hash: &str) -> &'static str {
    if hash.starts_with("a_") { "gif" } else { "png" }
}

// ---------------------------------------------------------------------------------------------
// What we're copying, in one shape for both ways in
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Serialize)]
struct Source {
    /// "template" or "bot"
    kind: &'static str,
    /// Template code or Discord server id.
    id: String,
    name: String,
    description: Option<String>,
    /// Discord CDN address of the icon (downloaded on import, never shown from Discord).
    #[serde(skip)]
    icon: Option<String>,
    verification_level: u8,
    #[serde(skip)]
    system_channel: Option<String>,
    #[serde(skip)]
    rules_channel: Option<String>,
    roles: Vec<SRole>,
    channels: Vec<SChannel>,
    emojis: Vec<SEmoji>,
    skipped: Skipped,
}

#[derive(Debug, Default, Clone, Serialize)]
struct SRole {
    #[serde(skip)]
    id: String,
    name: String,
    color: u32,
    #[serde(skip)]
    hoist: bool,
    #[serde(skip)]
    mentionable: bool,
    #[serde(skip)]
    permissions: u64,
    #[serde(skip)]
    position: i64,
    #[serde(skip)]
    everyone: bool,
}

#[derive(Debug, Default, Clone, Serialize)]
struct SChannel {
    id: String,
    #[serde(rename = "type")]
    kind: u8,
    name: String,
    #[serde(skip)]
    topic: Option<String>,
    #[serde(skip)]
    position: i64,
    parent_id: Option<String>,
    #[serde(skip)]
    slowmode: u32,
    #[serde(skip)]
    overwrites: Vec<(String, u64, u64)>,
    #[serde(skip)]
    tags: Vec<ForumTag>,
}

#[derive(Debug, Default, Clone, Serialize)]
struct SEmoji {
    #[serde(skip)]
    id: String,
    name: String,
    #[serde(skip)]
    animated: bool,
}

/// Things that have no place on Phoenix, counted so the owner knows.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Skipped {
    /// Roles Discord manages for bots, boosts and integrations.
    roles: u32,
    /// Channel permissions for single members (their accounts don't exist here yet).
    member_permissions: u32,
    /// Threads and channel types Phoenix doesn't have.
    channels: u32,
    /// Over the role or channel limits.
    over_limit: u32,
}

/// Ids in templates are numbers; in the API they're strings.
fn sid(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn bits(v: &Value) -> u64 {
    match v {
        Value::String(s) => s.parse().unwrap_or(0),
        Value::Number(n) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

fn text(v: &Value, max: usize) -> Option<String> {
    v.as_str().map(|s| s.chars().take(max).collect::<String>()).filter(|s| !s.trim().is_empty())
}

/// Turn a guild object (from the API, or a template's `serialized_source_guild`) and its channels
/// into a `Source`. `guild_id` tells which role is @everyone in API data (templates use id 0).
fn parse_guild(g: &Value, channels: &[Value], guild_id: Option<&str>) -> Source {
    let mut src = Source {
        name: g["name"].as_str().unwrap_or("Imported server").chars().take(100).collect(),
        description: text(&g["description"], 1024),
        verification_level: g["verification_level"].as_u64().unwrap_or(0).min(4) as u8,
        system_channel: sid(&g["system_channel_id"]),
        rules_channel: sid(&g["rules_channel_id"]),
        ..Default::default()
    };
    for (i, r) in g["roles"].as_array().into_iter().flatten().enumerate() {
        let Some(rid) = sid(&r["id"]) else { continue };
        let everyone = rid == "0" || Some(rid.as_str()) == guild_id || (r["name"] == "@everyone" && r["position"].as_i64().unwrap_or(0) == 0);
        if !everyone && (r["managed"].as_bool().unwrap_or(false) || !r["tags"]["bot_id"].is_null() || !r["tags"]["integration_id"].is_null()
            || r["tags"].get("premium_subscriber").is_some())
        {
            src.skipped.roles += 1;
            continue;
        }
        src.roles.push(SRole {
            id: rid,
            name: r["name"].as_str().unwrap_or("role").chars().take(100).collect(),
            color: r["color"].as_u64().unwrap_or(0).min(0xFF_FFFF) as u32,
            hoist: r["hoist"].as_bool().unwrap_or(false),
            mentionable: r["mentionable"].as_bool().unwrap_or(false),
            permissions: bits(&r["permissions"]) & perms::ALL,
            // Templates have no positions: they list roles from the top down.
            position: r["position"].as_i64().unwrap_or(-(i as i64)),
            everyone,
        });
    }
    let known_roles: HashSet<String> = src.roles.iter().map(|r| r.id.clone()).collect();
    let mut seen = 0;
    for c in channels {
        let kind = c["type"].as_u64().unwrap_or(99) as u8;
        let Some(cid) = sid(&c["id"]) else { continue };
        if !channel_type::is_server_type(kind) {
            src.skipped.channels += 1;
            continue;
        }
        if seen >= MAX_CHANNELS {
            src.skipped.over_limit += 1;
            continue;
        }
        seen += 1;
        let mut overwrites = Vec::new();
        for o in c["permission_overwrites"].as_array().into_iter().flatten() {
            let Some(target) = sid(&o["id"]) else { continue };
            // type 0 = role, 1 = member. Templates also use "role"/"member" in old exports.
            let member = o["type"] == 1 || o["type"] == "member";
            if member || !known_roles.contains(&target) {
                src.skipped.member_permissions += u32::from(member);
                continue;
            }
            overwrites.push((target, bits(&o["allow"]) & perms::ALL, bits(&o["deny"]) & perms::ALL));
        }
        let tags = c["available_tags"]
            .as_array()
            .into_iter()
            .flatten()
            .take(20)
            .filter_map(|t| {
                Some(ForumTag {
                    id: String::new(),
                    name: text(&t["name"], 20)?,
                    emoji: text(&t["emoji_name"], 32),
                    moderated: t["moderated"].as_bool().unwrap_or(false),
                })
            })
            .collect();
        src.channels.push(SChannel {
            id: cid,
            kind,
            name: c["name"].as_str().unwrap_or("channel").chars().take(100).collect(),
            topic: text(&c["topic"], 1024),
            position: c["position"].as_i64().unwrap_or(0),
            parent_id: sid(&c["parent_id"]),
            slowmode: c["rate_limit_per_user"].as_u64().unwrap_or(0).min(21_600) as u32,
            overwrites,
            tags,
        });
    }
    // Parents must be categories we're bringing over.
    let cats: HashSet<String> = src.channels.iter().filter(|c| c.kind == channel_type::CATEGORY).map(|c| c.id.clone()).collect();
    for c in src.channels.iter_mut() {
        if c.kind == channel_type::CATEGORY || c.parent_id.as_ref().is_some_and(|p| !cats.contains(p)) {
            c.parent_id = None;
        }
    }
    // Highest roles last, like Discord positions; the limit drops the lowest.
    src.roles.sort_by_key(|r| (!r.everyone, r.position));
    if src.roles.len() > MAX_ROLES + 1 {
        src.skipped.over_limit += (src.roles.len() - MAX_ROLES - 1) as u32;
        let cut = src.roles.len() - MAX_ROLES - 1;
        let everyone = src.roles.iter().position(|r| r.everyone);
        let mut kept: Vec<SRole> = Vec::new();
        if let Some(e) = everyone {
            kept.push(src.roles[e].clone());
        }
        kept.extend(src.roles.iter().filter(|r| !r.everyone).skip(cut).cloned());
        src.roles = kept;
    }
    for e in g["emojis"].as_array().into_iter().flatten() {
        let (Some(eid), Some(name)) = (sid(&e["id"]), e["name"].as_str()) else { continue };
        if e["managed"].as_bool().unwrap_or(false) || e["available"] == false {
            continue;
        }
        src.emojis.push(SEmoji { id: eid, name: name.to_owned(), animated: e["animated"].as_bool().unwrap_or(false) });
    }
    src
}

/// The code in discord.new/CODE, discord.com/template/CODE, or a bare code.
fn template_code(input: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?:discord\.new/|/template/)([A-Za-z0-9_-]{2,64})").unwrap());
    let s = input.trim();
    if let Some(c) = re.captures(s) {
        return Some(c[1].to_owned());
    }
    (s.len() >= 2 && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| s.to_owned())
}

fn template_source(state: &AppState, t: &Value, code: &str) -> Source {
    let g = &t["serialized_source_guild"];
    let channels: Vec<Value> = g["channels"].as_array().cloned().unwrap_or_default();
    let mut src = parse_guild(g, &channels, None);
    src.kind = "template";
    src.id = code.to_owned();
    if let (Some(hash), Some(gid)) = (g["icon_hash"].as_str(), sid(&t["source_guild_id"])) {
        src.icon = Some(format!("{}/icons/{gid}/{hash}.{}?size=512", cdn_base(state), image_ext(hash)));
    }
    src
}

async fn bot_source(state: &AppState, token: &str, guild_id: &str) -> ApiResult<Source> {
    if !guild_id.bytes().all(|b| b.is_ascii_digit()) || guild_id.is_empty() {
        return Err(ApiError::bad("Pick the Discord server to copy."));
    }
    let g = discord_get(state, &format!("/guilds/{guild_id}"), Some(token)).await?;
    let channels = discord_get(state, &format!("/guilds/{guild_id}/channels"), Some(token)).await?;
    let channels = channels.as_array().cloned().unwrap_or_default();
    let mut src = parse_guild(&g, &channels, Some(guild_id));
    src.kind = "bot";
    src.id = guild_id.to_owned();
    if let Some(hash) = g["icon"].as_str() {
        src.icon = Some(format!("{}/icons/{guild_id}/{hash}.{}?size=512", cdn_base(state), image_ext(hash)));
    }
    Ok(src)
}

fn clean_token(t: &str) -> ApiResult<String> {
    let t = t.trim().trim_start_matches("Bot ").trim();
    if t.len() < 20 || t.len() > 200 || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) {
        return Err(ApiError::bad("That doesn't look like a Discord bot token."));
    }
    Ok(t.to_owned())
}

#[derive(Deserialize, Default)]
pub struct ImportBody {
    /// A template link or code.
    template: Option<String>,
    /// A template exactly as Discord's API returns it, for instances that can't reach Discord.
    template_json: Option<Value>,
    /// The migration bot's token and the Discord server it should copy.
    bot_token: Option<String>,
    guild_id: Option<String>,
    /// Name for the new server (defaults to the Discord server's).
    name: Option<String>,
    /// Bot imports: copy custom emoji (default on).
    emojis: Option<bool>,
    /// Bot imports: copy message history (default on).
    messages: Option<bool>,
    /// Newest messages per channel to copy (default 1000, at most 10000).
    messages_per_channel: Option<u32>,
    /// Bot imports: copy files in messages (default on).
    attachments: Option<bool>,
}

async fn load_source(state: &AppState, body: &ImportBody) -> ApiResult<(Source, Option<String>)> {
    if let Some(token) = body.bot_token.as_deref().filter(|t| !t.trim().is_empty()) {
        let token = clean_token(token)?;
        let src = bot_source(state, &token, body.guild_id.as_deref().unwrap_or("").trim()).await?;
        return Ok((src, Some(token)));
    }
    if let Some(t) = &body.template_json {
        let code = t["code"].as_str().unwrap_or("file").to_owned();
        if !t["serialized_source_guild"].is_object() {
            return Err(ApiError::bad("That file isn't a Discord server template."));
        }
        return Ok((template_source(state, t, &code), None));
    }
    let input = body.template.as_deref().unwrap_or("");
    let code = template_code(input).ok_or_else(|| ApiError::bad("Paste a Discord template link, like https://discord.new/abc123."))?;
    let t = discord_get(state, &format!("/guilds/templates/{code}"), None).await?;
    Ok((template_source(state, &t, &code), None))
}

// ---------------------------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------------------------

/// POST /discord-import/bot: check a migration bot's token. Lists the Discord servers it's in
/// and gives the link to add it to another one.
pub async fn bot_info(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ImportBody>,
) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let token = clean_token(body.bot_token.as_deref().unwrap_or(""))?;
    let me = discord_get(&state, "/users/@me", Some(&token)).await?;
    let guilds = discord_get(&state, "/users/@me/guilds", Some(&token)).await?;
    let app_id = sid(&me["id"]).unwrap_or_default();
    let guilds: Vec<Value> = guilds
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| json!({ "id": sid(&g["id"]), "name": g["name"] }))
        .collect();
    Ok(Json(json!({
        "bot": { "id": app_id, "username": me["username"] },
        "guilds": guilds,
        "invite_url": format!("https://discord.com/oauth2/authorize?client_id={app_id}&scope=bot&permissions={BOT_PERMISSIONS}"),
    })))
}

/// POST /discord-import/preview: what an import would bring over, without making anything.
pub async fn preview(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ImportBody>,
) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let (src, _) = load_source(&state, &body).await?;
    let mut v = serde_json::to_value(&src).unwrap_or_default();
    v["emojis"] = json!(src.emojis.len());
    // Top role first, as Discord shows them.
    v["roles"] = json!(src.roles.iter().rev().filter(|r| !r.everyone).map(|r| json!({ "name": r.name, "color": r.color })).collect::<Vec<_>>());
    Ok(Json(v))
}

/// POST /discord-import: make the server. Bot imports keep copying emoji and messages in the
/// background; follow along with GET /servers/{id}/imports or SERVER_IMPORT_UPDATE events.
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ImportBody>,
) -> ApiResult<Json<Value>> {
    user.require_human()?;
    super::servers::check_room(&state, user.id).await?;
    let (running,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM server_imports WHERE user_id = ? AND status = 'running'")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if running >= 2 {
        return Err(ApiError::bad("Wait for your other imports to finish first."));
    }
    let (src, token) = load_source(&state, &body).await?;
    let icon = match &src.icon {
        Some(url) => save_media(&state, user.id, url, "icon.png").await,
        None => None,
    };
    let name = body.name.as_deref().map(str::trim).filter(|n| n.chars().count() >= 2).map(str::to_owned).unwrap_or_else(|| src.name.clone());
    let map = build(&state, user.id, &src, &name, icon).await?;
    let sid = map.server;

    let mut options = json!({ "emojis": false, "messages": false, "attachments": false });
    let background = token.is_some() && (body.emojis.unwrap_or(true) || body.messages.unwrap_or(true));
    if token.is_some() {
        options = json!({
            "emojis": body.emojis.unwrap_or(true),
            "messages": body.messages.unwrap_or(true),
            "attachments": body.attachments.unwrap_or(true),
            "messages_per_channel": body.messages_per_channel.unwrap_or(DEFAULT_HISTORY).clamp(1, MAX_HISTORY),
        });
    }
    let job_id = state.id();
    let progress = Progress { stage: if background { "starting".into() } else { "done".into() }, ..Default::default() };
    sqlx::query(
        "INSERT INTO server_imports (id, server_id, user_id, source, source_id, source_name, status, options, progress, finished_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, IF(? = 'done', CURRENT_TIMESTAMP(3), NULL))",
    )
    .bind(job_id)
    .bind(sid)
    .bind(user.id)
    .bind(src.kind)
    .bind(&src.id)
    .bind(&src.name)
    .bind(if background { "running" } else { "done" })
    .bind(options.to_string())
    .bind(serde_json::to_string(&progress).unwrap_or_default())
    .bind(if background { "running" } else { "done" })
    .execute(&state.db)
    .await?;
    crate::audit::log(&state, sid, Some(user.id), "server_import", None, None, json!({ "source": src.kind, "name": src.name })).await;

    let payload = server_payload(&state, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    state.gateway.dispatch(Target::Users(vec![user.id]), "SERVER_CREATE", &payload);
    if let (true, Some(token)) = (background, token) {
        let job = Job { id: job_id, user_id: user.id, token, src, map, options, progress };
        tokio::spawn(run(state.clone(), job));
    }
    let import = load_job(&state, job_id).await?;
    Ok(Json(json!({ "server": payload, "import": import })))
}

/// GET /servers/{id}/imports: imports into this server (Manage Server).
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let p = perms::server_perms(&state.db, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_SERVER, "see imports")?;
    let ids: Vec<(u64,)> = sqlx::query_as("SELECT id FROM server_imports WHERE server_id = ? ORDER BY id DESC LIMIT 20")
        .bind(sid)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for (i,) in ids {
        if let Some(j) = load_job(&state, i).await? {
            out.push(j);
        }
    }
    Ok(Json(json!(out)))
}

/// POST /servers/{id}/imports/{import_id}/cancel: stop copying. What's copied stays.
pub async fn cancel(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, import_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let iid = id(&import_id)?;
    let p = perms::server_perms(&state.db, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_SERVER, "stop imports")?;
    sqlx::query("UPDATE server_imports SET status = 'cancelled', finished_at = CURRENT_TIMESTAMP(3) WHERE id = ? AND server_id = ? AND status = 'running'")
        .bind(iid)
        .bind(sid)
        .execute(&state.db)
        .await?;
    let job = load_job(&state, iid).await?.ok_or(ApiError::NotFound("Import"))?;
    Ok(Json(job))
}

async fn load_job(state: &AppState, job_id: u64) -> ApiResult<Option<Value>> {
    type Row = (u64, u64, String, String, String, Option<String>, Option<String>, Option<String>, chrono::DateTime<chrono::Utc>, Option<chrono::DateTime<chrono::Utc>>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, server_id, source, source_name, status, options, progress, error, created_at, finished_at FROM server_imports WHERE id = ?",
    )
    .bind(job_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|r| {
        json!({
            "id": r.0.to_string(),
            "server_id": r.1.to_string(),
            "source": r.2,
            "source_name": r.3,
            "status": r.4,
            "options": r.5.and_then(|o| serde_json::from_str::<Value>(&o).ok()),
            "progress": r.6.and_then(|o| serde_json::from_str::<Value>(&o).ok()),
            "error": r.7,
            "created_at": r.8,
            "finished_at": r.9,
        })
    }))
}

/// Imports that were running when the server stopped can't go on: the bot token is gone.
pub async fn recover(state: &AppState) {
    // In a cluster another node may still be running an import, so leave them be.
    if !state.cfg.cluster.valkey_url.is_empty() {
        return;
    }
    let _ = sqlx::query(
        "UPDATE server_imports SET status = 'failed', error = 'Phoenix restarted during the import. Start a new import to copy the rest.', \
         finished_at = CURRENT_TIMESTAMP(3) WHERE status = 'running'",
    )
    .execute(&state.db)
    .await;
}

// ---------------------------------------------------------------------------------------------
// Making the server
// ---------------------------------------------------------------------------------------------

/// Discord ids to the new Phoenix ids.
struct IdMap {
    server: u64,
    roles: HashMap<String, u64>,
    channels: HashMap<String, u64>,
}

async fn build(state: &AppState, owner: u64, src: &Source, name: &str, icon: Option<String>) -> ApiResult<IdMap> {
    let sid = state.id();
    let mut map = IdMap { server: sid, roles: HashMap::new(), channels: HashMap::new() };
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO servers (id, name, description, icon_url, owner_id, verification_level) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(sid)
        .bind(name.chars().take(100).collect::<String>())
        .bind(&src.description)
        .bind(icon)
        .bind(owner)
        .bind(src.verification_level)
        .execute(&mut *tx)
        .await?;
    let everyone_perms = src.roles.iter().find(|r| r.everyone).map(|r| r.permissions).unwrap_or(perms::DEFAULT_EVERYONE);
    sqlx::query("INSERT INTO roles (id, server_id, name, position, permissions) VALUES (?, ?, '@everyone', 0, ?)")
        .bind(sid)
        .bind(sid)
        .bind(everyone_perms)
        .execute(&mut *tx)
        .await?;
    let mut position = 0;
    for r in &src.roles {
        if r.everyone {
            map.roles.insert(r.id.clone(), sid);
            continue;
        }
        position += 1;
        let rid = state.id();
        map.roles.insert(r.id.clone(), rid);
        sqlx::query("INSERT INTO roles (id, server_id, name, color, position, permissions, hoist, mentionable) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(rid)
            .bind(sid)
            .bind(&r.name)
            .bind(r.color)
            .bind(position)
            .bind(r.permissions)
            .bind(r.hoist)
            .bind(r.mentionable)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("INSERT INTO members (server_id, user_id) VALUES (?, ?)").bind(sid).bind(owner).execute(&mut *tx).await?;

    for c in &src.channels {
        map.channels.insert(c.id.clone(), state.id());
    }
    let mut first_text = None;
    for c in &src.channels {
        let cid = map.channels[&c.id];
        let cname = super::channels::clean_channel_name(c.kind, &c.name).unwrap_or_else(|_| "channel".into());
        let parent = c.parent_id.as_ref().and_then(|p| map.channels.get(p)).copied();
        let tags = (!c.tags.is_empty()).then(|| {
            let tags: Vec<ForumTag> = c.tags.iter().map(|t| ForumTag { id: state.id().to_string(), ..t.clone() }).collect();
            serde_json::to_string(&tags).unwrap_or_default()
        });
        if first_text.is_none() && c.kind == channel_type::TEXT {
            first_text = Some(cid);
        }
        sqlx::query("INSERT INTO channels (id, server_id, type, name, topic, parent_id, position, slowmode_seconds, available_tags) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(cid)
            .bind(sid)
            .bind(c.kind)
            .bind(cname)
            .bind(&c.topic)
            .bind(parent)
            .bind(c.position.clamp(0, 10_000) as i32)
            .bind(c.slowmode)
            .bind(tags)
            .execute(&mut *tx)
            .await?;
        for (target, allow, deny) in &c.overwrites {
            let Some(rid) = map.roles.get(target) else { continue };
            sqlx::query("INSERT IGNORE INTO channel_overwrites (channel_id, target_id, target_type, allow_bits, deny_bits) VALUES (?, ?, 0, ?, ?)")
                .bind(cid)
                .bind(rid)
                .bind(allow)
                .bind(deny)
                .execute(&mut *tx)
                .await?;
        }
    }
    // A server with nowhere to talk isn't much use.
    if first_text.is_none() {
        let cid = state.id();
        first_text = Some(cid);
        sqlx::query("INSERT INTO channels (id, server_id, type, name, position) VALUES (?, ?, 0, 'general', 0)")
            .bind(cid)
            .bind(sid)
            .execute(&mut *tx)
            .await?;
    }
    let system = src.system_channel.as_ref().and_then(|c| map.channels.get(c)).copied().or(first_text);
    let rules = src.rules_channel.as_ref().and_then(|c| map.channels.get(c)).copied();
    sqlx::query("UPDATE servers SET system_channel_id = ?, rules_channel_id = ? WHERE id = ?")
        .bind(system)
        .bind(rules)
        .bind(sid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(map)
}

// ---------------------------------------------------------------------------------------------
// The migration bot's background copy
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Progress {
    /// starting, emojis, messages, done
    stage: String,
    channels_done: u32,
    channels_total: u32,
    current_channel: Option<String>,
    messages: u64,
    files: u64,
    files_skipped: u64,
    emojis: u64,
    /// Channels the bot wasn't allowed to read.
    channels_no_access: u32,
    /// Discord sent messages with no text: the bot needs the Message Content intent.
    no_content: bool,
}

struct Job {
    id: u64,
    user_id: u64,
    token: String,
    src: Source,
    map: IdMap,
    options: Value,
    progress: Progress,
}

enum Stop {
    Cancelled,
    Failed(String),
}

impl From<ApiError> for Stop {
    fn from(e: ApiError) -> Self {
        Stop::Failed(e.to_string())
    }
}

async fn run(state: AppState, mut job: Job) {
    let result = copy_all(&state, &mut job).await;
    job.progress.stage = "done".into();
    job.progress.current_channel = None;
    let (status, error) = match result {
        Ok(()) => ("done", None),
        Err(Stop::Cancelled) => ("cancelled", None),
        Err(Stop::Failed(e)) => {
            tracing::warn!(import = job.id, "discord import failed: {e}");
            ("failed", Some(e.chars().take(500).collect::<String>()))
        }
    };
    let _ = sqlx::query(
        "UPDATE server_imports SET status = IF(status = 'cancelled', 'cancelled', ?), error = ?, progress = ?, finished_at = COALESCE(finished_at, CURRENT_TIMESTAMP(3)) WHERE id = ?",
    )
    .bind(status)
    .bind(error)
    .bind(serde_json::to_string(&job.progress).unwrap_or_default())
    .bind(job.id)
    .execute(&state.db)
    .await;
    announce(&state, &job).await;
}

async fn announce(state: &AppState, job: &Job) {
    if let Ok(Some(j)) = load_job(state, job.id).await {
        state.gateway.dispatch(Target::Users(vec![job.user_id]), "SERVER_IMPORT_UPDATE", j);
    }
}

async fn save_progress(state: &AppState, job: &Job) -> Result<(), Stop> {
    let (status,): (String,) = sqlx::query_as("SELECT status FROM server_imports WHERE id = ?")
        .bind(job.id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| Stop::Failed(e.to_string()))?;
    if status != "running" {
        return Err(Stop::Cancelled);
    }
    sqlx::query("UPDATE server_imports SET progress = ? WHERE id = ?")
        .bind(serde_json::to_string(&job.progress).unwrap_or_default())
        .bind(job.id)
        .execute(&state.db)
        .await
        .map_err(|e| Stop::Failed(e.to_string()))?;
    announce(state, job).await;
    Ok(())
}

async fn copy_all(state: &AppState, job: &mut Job) -> Result<(), Stop> {
    let mut emoji_map: HashMap<String, (u64, String, bool)> = HashMap::new();
    if job.options["emojis"].as_bool().unwrap_or(false) {
        job.progress.stage = "emojis".into();
        save_progress(state, job).await?;
        copy_emojis(state, job, &mut emoji_map).await?;
    }
    if job.options["messages"].as_bool().unwrap_or(false) {
        job.progress.stage = "messages".into();
        let channels: Vec<SChannel> = job
            .src
            .channels
            .iter()
            .filter(|c| matches!(c.kind, channel_type::TEXT | channel_type::ANNOUNCEMENT))
            .cloned()
            .collect();
        job.progress.channels_total = channels.len() as u32;
        save_progress(state, job).await?;
        let mut authors = Authors::default();
        for c in channels {
            job.progress.current_channel = Some(c.name.clone());
            save_progress(state, job).await?;
            copy_channel(state, job, &c, &emoji_map, &mut authors).await?;
            job.progress.channels_done += 1;
        }
    }
    Ok(())
}

async fn copy_emojis(state: &AppState, job: &mut Job, out: &mut HashMap<String, (u64, String, bool)>) -> Result<(), Stop> {
    let sid = job.map.server;
    let max = crate::flares::perks_for(state, sid).await.emoji.min(super::expression::MAX_EMOJIS) as usize;
    let mut used: HashSet<String> = HashSet::new();
    let emojis = job.src.emojis.clone();
    for e in emojis.iter().take(max) {
        let mut name: String = e.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(32).collect();
        if name.len() < 2 {
            name = format!("emoji_{}", out.len() + 1);
        }
        let base = name.clone();
        let mut n = 1;
        while used.contains(&name.to_lowercase()) {
            n += 1;
            name = format!("{}{n}", &base[..base.len().min(29)]);
        }
        let ext = if e.animated { "gif" } else { "png" };
        let url = format!("{}/emojis/{}.{ext}", cdn_base(state), e.id);
        let Some(saved) = save_media(state, job.user_id, &url, &format!("{name}.{ext}")).await else { continue };
        let eid = state.id();
        let ok = sqlx::query("INSERT INTO emojis (id, server_id, name, url, animated, creator_id) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(eid)
            .bind(sid)
            .bind(&name)
            .bind(&saved)
            .bind(e.animated)
            .bind(job.user_id)
            .execute(&state.db)
            .await
            .is_ok();
        if ok {
            used.insert(name.to_lowercase());
            out.insert(e.id.clone(), (eid, name, e.animated));
            job.progress.emojis += 1;
        }
    }
    if !out.is_empty() {
        let list = super::expression::load_emojis(&state.db, sid).await?;
        state.gateway.dispatch(Target::Server(sid), "SERVER_EMOJIS_UPDATE", json!({ "server_id": sid.to_string(), "emojis": list }));
    }
    Ok(())
}

/// Each Discord author gets a stable stand-in id (so messages group by author) and their picture
/// is copied once.
#[derive(Default)]
struct Authors {
    ids: HashMap<String, u64>,
    avatars: HashMap<String, Option<String>>,
}

impl Authors {
    async fn get(&mut self, state: &AppState, uploader: u64, a: &Value) -> (u64, String, Option<String>) {
        let did = sid(&a["id"]).unwrap_or_default();
        let name: String = a["global_name"].as_str().or(a["username"].as_str()).unwrap_or("Discord user").chars().take(80).collect();
        let pid = *self.ids.entry(did.clone()).or_insert_with(|| state.id());
        let avatar = match (self.avatars.get(&did), a["avatar"].as_str()) {
            (Some(v), _) => v.clone(),
            (None, Some(hash)) if self.avatars.len() < MAX_AVATARS => {
                let url = format!("{}/avatars/{did}/{hash}.png?size=128", cdn_base(state));
                let saved = save_media(state, uploader, &url, "avatar.png").await;
                self.avatars.insert(did, saved.clone());
                saved
            }
            _ => None,
        };
        (pid, name, avatar)
    }
}

async fn copy_channel(
    state: &AppState,
    job: &mut Job,
    c: &SChannel,
    emojis: &HashMap<String, (u64, String, bool)>,
    authors: &mut Authors,
) -> Result<(), Stop> {
    let Some(&cid) = job.map.channels.get(&c.id) else { return Ok(()) };
    let want = job.options["messages_per_channel"].as_u64().unwrap_or(DEFAULT_HISTORY as u64) as usize;
    let files = job.options["attachments"].as_bool().unwrap_or(false);
    let max_file = (state.cfg.storage.max_upload_mb * 1024 * 1024) as usize;

    // Newest first from Discord; we post them oldest first.
    let mut all: Vec<Value> = Vec::new();
    let mut before: Option<String> = None;
    while all.len() < want {
        let limit = (want - all.len()).min(100);
        let path = match &before {
            Some(b) => format!("/channels/{}/messages?limit={limit}&before={b}", c.id),
            None => format!("/channels/{}/messages?limit={limit}", c.id),
        };
        let page = match discord_get(state, &path, Some(&job.token)).await {
            Ok(p) => p,
            Err(ApiError::Forbidden(_)) => {
                job.progress.channels_no_access += 1;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        let page = page.as_array().cloned().unwrap_or_default();
        if page.is_empty() {
            break;
        }
        before = page.last().and_then(|m| sid(&m["id"]));
        let short = page.len() < limit;
        all.extend(page);
        if short {
            break;
        }
        // Check for a cancel between pages.
        save_progress(state, job).await?;
    }
    all.reverse();
    if !all.is_empty()
        && all.iter().all(|m| m["content"].as_str().unwrap_or("").is_empty()
            && m["attachments"].as_array().is_none_or(|a| a.is_empty())
            && m["embeds"].as_array().is_none_or(|a| a.is_empty()))
    {
        job.progress.no_content = true;
    }

    let mut ids: HashMap<String, u64> = HashMap::new();
    let mut last = None;
    for (n, m) in all.iter().enumerate() {
        let kind = m["type"].as_u64().unwrap_or(0);
        if !matches!(kind, 0 | 19 | 20 | 23) {
            continue;
        }
        let mut content = rewrite(m, &job.map, emojis);
        let mut embeds: Vec<crate::embeds::Embed> = Vec::new();
        for e in m["embeds"].as_array().into_iter().flatten() {
            if e["type"].as_str().unwrap_or("rich") == "rich" {
                if let Ok(inp) = serde_json::from_value::<super::webhooks::InEmbed>(e.clone()) {
                    embeds.push(super::webhooks::convert(inp));
                }
            }
        }
        embeds.truncate(10);
        if content.is_empty() {
            if let Some(s) = m["sticker_items"].as_array().and_then(|s| s.first()) {
                content = format!("*Sticker: {}*", s["name"].as_str().unwrap_or("sticker"));
            }
        }
        let mut atts = Vec::new();
        for a in m["attachments"].as_array().into_iter().flatten().take(10) {
            let fname = a["filename"].as_str().unwrap_or("file");
            let size = a["size"].as_u64().unwrap_or(0) as usize;
            let url = a["url"].as_str().unwrap_or("");
            let mut saved = None;
            if files && size <= max_file && (url.starts_with("https://") || url.starts_with("http://")) {
                if let Some(bytes) = download(state, url, max_file).await {
                    saved = super::attachments::store_bytes(state, job.user_id, cid, fname, &bytes, text(&a["description"], 1024)).await.ok();
                }
            }
            match saved {
                Some(aid) => {
                    atts.push(aid);
                    job.progress.files += 1;
                }
                None => {
                    job.progress.files_skipped += 1;
                    content.push_str(&format!("\n-# 📎 {fname} (not copied)"));
                }
            }
        }
        let content = content.trim().chars().take(4000).collect::<String>();
        if content.is_empty() && atts.is_empty() && embeds.is_empty() {
            continue;
        }
        let (author_id, author_name, avatar) = authors.get(state, job.user_id, &m["author"]).await;
        let mid = state.id();
        let reply_to = sid(&m["message_reference"]["message_id"]).and_then(|r| ids.get(&r)).copied();
        let created = m["timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&chrono::Utc)).unwrap_or_else(chrono::Utc::now);
        let edited = m["edited_timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&chrono::Utc));
        let pinned = m["pinned"].as_bool().unwrap_or(false);
        let author = json!({ "name": author_name, "avatar_url": avatar, "imported": true });
        sqlx::query(
            "INSERT INTO messages (id, channel_id, author_id, content, reply_to_id, embeds, webhook_id, webhook_author, created_at, edited_at, pinned, pinned_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, IF(?, CURRENT_TIMESTAMP(3), NULL))",
        )
        .bind(mid)
        .bind(cid)
        .bind(job.user_id)
        .bind(&content)
        .bind(reply_to)
        .bind((!embeds.is_empty()).then(|| serde_json::to_string(&embeds).unwrap_or_default()))
        .bind(author_id)
        .bind(author.to_string())
        .bind(created)
        .bind(edited)
        .bind(pinned)
        .bind(pinned)
        .execute(&state.db)
        .await
        .map_err(|e| Stop::Failed(e.to_string()))?;
        for aid in atts {
            let _ = sqlx::query("UPDATE attachments SET message_id = ? WHERE id = ?").bind(mid).bind(aid).execute(&state.db).await;
        }
        if let Some(did) = sid(&m["id"]) {
            ids.insert(did, mid);
        }
        last = Some(mid);
        job.progress.messages += 1;
        if n % 200 == 199 {
            save_progress(state, job).await?;
        }
    }
    if let Some(last) = last {
        let _ = sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?").bind(last).bind(cid).execute(&state.db).await;
    }
    Ok(())
}

/// Point mentions of channels, roles and emoji at their copies. People's mentions become plain
/// names, since their accounts aren't here yet.
fn rewrite(m: &Value, map: &IdMap, emojis: &HashMap<String, (u64, String, bool)>) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"<@!?(\d+)>|<@&(\d+)>|<#(\d+)>|<(a?):(\w{1,32}):(\d+)>").unwrap());
    let names: HashMap<String, String> = m["mentions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| Some((sid(&u["id"])?, u["global_name"].as_str().or(u["username"].as_str())?.to_owned())))
        .collect();
    let content = m["content"].as_str().unwrap_or("");
    re.replace_all(content, |c: &regex::Captures| {
        if let Some(u) = c.get(1) {
            format!("@{}", names.get(u.as_str()).map(String::as_str).unwrap_or("someone"))
        } else if let Some(r) = c.get(2) {
            match map.roles.get(r.as_str()) {
                Some(id) => format!("<@&{id}>"),
                None => "@deleted-role".into(),
            }
        } else if let Some(ch) = c.get(3) {
            match map.channels.get(ch.as_str()) {
                Some(id) => format!("<#{id}>"),
                None => "#deleted-channel".into(),
            }
        } else {
            let name = &c[5];
            match emojis.get(&c[6]) {
                Some((id, new_name, animated)) => format!("<{}:{new_name}:{id}>", if *animated { "a" } else { "" }),
                None => format!(":{name}:"),
            }
        }
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_codes() {
        assert_eq!(template_code("https://discord.new/hgM48av5Q69A").as_deref(), Some("hgM48av5Q69A"));
        assert_eq!(template_code("https://discord.com/template/abc-123").as_deref(), Some("abc-123"));
        assert_eq!(template_code("  abc123 ").as_deref(), Some("abc123"));
        assert_eq!(template_code("not a code!"), None);
        assert_eq!(template_code(""), None);
    }

    #[test]
    fn parses_template() {
        let g = json!({
            "name": "Gaming",
            "description": null,
            "verification_level": 1,
            "system_channel_id": 2,
            "roles": [
                { "id": 0, "name": "@everyone", "permissions": "104324673", "color": 0 },
                { "id": 1, "name": "Mods", "permissions": "8", "color": 3447003, "hoist": true },
                { "id": 5, "name": "Booster", "permissions": "0", "color": 1, "tags": { "premium_subscriber": null } }
            ],
            "channels": [
                { "id": 1, "type": 4, "name": "Text", "position": 0, "parent_id": null, "permission_overwrites": [] },
                { "id": 2, "type": 0, "name": "General Chat", "position": 0, "parent_id": 1,
                  "permission_overwrites": [ { "id": 1, "type": 0, "allow": "1024", "deny": "0" }, { "id": 9, "type": 1, "allow": "0", "deny": "1024" } ] },
                { "id": 3, "type": 11, "name": "a thread", "parent_id": 2 },
                { "id": 4, "type": 15, "name": "help", "parent_id": 7, "available_tags": [ { "name": "Solved", "emoji_name": "✅" } ] }
            ]
        });
        let chans = g["channels"].as_array().unwrap().clone();
        let s = parse_guild(&g, &chans, None);
        assert_eq!(s.roles.len(), 2);
        assert!(s.roles[0].everyone);
        assert_eq!(s.roles[1].name, "Mods");
        assert_eq!(s.skipped.roles, 1);
        assert_eq!(s.channels.len(), 3);
        assert_eq!(s.skipped.channels, 1);
        assert_eq!(s.skipped.member_permissions, 1);
        assert_eq!(s.channels[1].overwrites, vec![("1".to_string(), 1024, 0)]);
        assert_eq!(s.channels[1].parent_id.as_deref(), Some("1"));
        // Parent 7 isn't a category we have.
        assert_eq!(s.channels[2].parent_id, None);
        assert_eq!(s.channels[2].tags.len(), 1);
        assert_eq!(s.verification_level, 1);
    }

    #[test]
    fn rewrites_mentions() {
        let map = IdMap {
            server: 1,
            roles: HashMap::from([("10".to_string(), 100)]),
            channels: HashMap::from([("20".to_string(), 200)]),
        };
        let emojis = HashMap::from([("30".to_string(), (300, "party".to_string(), false))]);
        let m = json!({
            "content": "hi <@5> and <@!6> in <#20> <#21> <@&10> <:party:30> <a:gone:31>",
            "mentions": [ { "id": "5", "username": "ann", "global_name": "Ann" } ]
        });
        assert_eq!(rewrite(&m, &map, &emojis), "hi @Ann and @someone in <#200> #deleted-channel <@&100> <:party:300> :gone:");
    }
}
