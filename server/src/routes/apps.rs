//! Applications and bots: what the developer portal manages, slash command registration, and
//! adding a bot to a server (the OAuth2 "bot" and "applications.commands" scopes).
//!
//! Shapes follow Discord's public API (ids as strings, `application_commands` options, permission
//! bits) so the Discord-compatible layer can serve them unchanged.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models;
use crate::perms;
use crate::state::AppState;

/// Application flags for privileged gateway intents (Discord's values). Phoenix has no verification
/// step, so the "limited" bits are what the portal toggles, and either bit turns the intent on.
#[allow(dead_code)] // used by the Discord-compatible gateway
pub const FLAG_PRESENCE: u32 = 1 << 12 | 1 << 13;
#[allow(dead_code)] // used by the Discord-compatible gateway
pub const FLAG_MEMBERS: u32 = 1 << 14 | 1 << 15;
pub const FLAG_MESSAGE_CONTENT: u32 = 1 << 18 | 1 << 19;
const EDITABLE_FLAGS: u32 = 1 << 13 | 1 << 15 | 1 << 19;

const MAX_APPS_PER_USER: i64 = 25;
const MAX_GLOBAL_COMMANDS: i64 = 100;
const MAX_CONTEXT_COMMANDS: i64 = 5;

#[derive(sqlx::FromRow)]
pub struct AppRow {
    pub id: u64,
    pub owner_id: u64,
    pub name: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub public_key: String,
    pub private_key: String,
    pub interactions_url: Option<String>,
    pub bot_public: bool,
    pub flags: u32,
    pub default_permissions: u64,
    pub redirect_uris: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub has_token: bool,
}

const APP_COLS: &str = "id, owner_id, name, description, icon_url, public_key, private_key, interactions_url, \
     bot_public, flags, default_permissions, redirect_uris, created_at, bot_token_hash IS NOT NULL AS has_token";

pub async fn load_app(state: &AppState, app_id: u64) -> ApiResult<Option<AppRow>> {
    Ok(sqlx::query_as(&format!("SELECT {APP_COLS} FROM applications WHERE id = ?"))
        .bind(app_id)
        .fetch_optional(&state.db)
        .await?)
}

impl AppRow {
    pub fn signing_key(&self) -> Option<SigningKey> {
        let bytes: [u8; 32] = hex::decode(&self.private_key).ok()?.try_into().ok()?;
        Some(SigningKey::from_bytes(&bytes))
    }

    /// What anyone can see (the add-a-bot page, the "APP" profile card).
    pub fn public_json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "name": self.name,
            "description": self.description,
            "icon": self.icon_url,
            "icon_url": self.icon_url,
            "bot_public": self.bot_public,
            "bot_require_code_grant": false,
            "flags": self.flags,
            "verify_key": self.public_key,
        })
    }

    /// Everything, for the owner and the bot itself.
    pub async fn full_json(&self, state: &AppState) -> ApiResult<Value> {
        let mut v = self.public_json();
        let (servers,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM app_installs WHERE application_id = ?")
            .bind(self.id)
            .fetch_one(&state.db)
            .await?;
        v["owner"] = serde_json::to_value(models::load_user(&state.db, self.owner_id).await?).unwrap();
        v["bot"] = serde_json::to_value(models::load_user(&state.db, self.id).await?).unwrap();
        v["has_bot_token"] = json!(self.has_token);
        v["interactions_endpoint_url"] = json!(self.interactions_url);
        v["redirect_uris"] = self
            .redirect_uris
            .as_deref()
            .and_then(|r| serde_json::from_str(r).ok())
            .unwrap_or_else(|| json!([]));
        v["install_params"] = json!({ "scopes": ["bot", "applications.commands"], "permissions": self.default_permissions.to_string() });
        v["approximate_guild_count"] = json!(servers);
        v["created_at"] = json!(self.created_at);
        v["online"] = json!(state.gateway.is_connected(self.id));
        Ok(v)
    }
}

/// The app, if this user owns it or is its bot.
pub async fn manageable(state: &AppState, user: &AuthUser, app_id: u64) -> ApiResult<AppRow> {
    let app = load_app(state, app_id).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.owner_id != user.id && app.id != user.id {
        return Err(ApiError::NotFound("Application"));
    }
    Ok(app)
}

/// The app, only for its owner (token resets, deleting, settings).
async fn owned(state: &AppState, user: &AuthUser, app_id: u64) -> ApiResult<AppRow> {
    user.require_human()?;
    let app = load_app(state, app_id).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.owner_id != user.id {
        return Err(ApiError::NotFound("Application"));
    }
    Ok(app)
}

fn clean_app_name(n: &str) -> ApiResult<String> {
    let n = n.trim();
    if !(2..=32).contains(&n.chars().count()) || n.chars().any(char::is_control) {
        return Err(ApiError::bad("App names are 2 to 32 characters."));
    }
    let lower = n.to_lowercase();
    if lower.contains("phoenix") && lower.contains("official") || lower.contains("clyde") {
        return Err(ApiError::bad("Pick a different name for your app."));
    }
    Ok(n.to_owned())
}

/// A free username for the bot user, made from the app name.
async fn bot_username(state: &AppState, name: &str) -> ApiResult<String> {
    let mut base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_whitespace() || c == '-' { '_' } else { c })
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '.')
        .take(24)
        .collect();
    while base.contains("..") {
        base = base.replace("..", ".");
    }
    if base.len() < 2 {
        base = "bot".into();
    }
    for i in 0..50u32 {
        let candidate = if i == 0 { base.clone() } else { format!("{base}_{}", rand::random::<u16>() % 10000) };
        let taken: Option<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
            .bind(&candidate)
            .fetch_optional(&state.db)
            .await?;
        if taken.is_none() {
            return Ok(candidate);
        }
    }
    Err(ApiError::Conflict("Couldn't find a free bot username. Try another name.".into()))
}

pub async fn list_mine(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Value>>> {
    user.require_human()?;
    let rows: Vec<AppRow> = sqlx::query_as(&format!("SELECT {APP_COLS} FROM applications WHERE owner_id = ? ORDER BY id"))
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.full_json(&state).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct NewApp {
    name: String,
    #[serde(default)]
    description: String,
}

pub async fn create(State(state): State<AppState>, user: AuthUser, Json(body): Json<NewApp>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let name = clean_app_name(&body.name)?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM applications WHERE owner_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_APPS_PER_USER {
        return Err(ApiError::bad(format!("You can have up to {MAX_APPS_PER_USER} apps.")));
    }
    let app_id = state.id();
    let username = bot_username(&state, &name).await?;
    let key = SigningKey::generate(&mut rand::rngs::OsRng);
    let mut tx = state.db.begin().await?;
    // The bot can't sign in with a password: "!" is never a valid hash.
    sqlx::query("INSERT INTO users (id, username, display_name, email, password_hash, bot) VALUES (?, ?, ?, ?, '!', TRUE)")
        .bind(app_id)
        .bind(&username)
        .bind(&name)
        .bind(format!("bot-{app_id}@bots.phoenix.invalid"))
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO applications (id, owner_id, name, description, public_key, private_key) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(app_id)
        .bind(user.id)
        .bind(&name)
        .bind(body.description.chars().take(400).collect::<String>())
        .bind(hex::encode(key.verifying_key().to_bytes()))
        .bind(hex::encode(key.to_bytes()))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let app = load_app(&state, app_id).await?.ok_or(ApiError::NotFound("Application"))?;
    Ok(Json(app.full_json(&state).await?))
}

/// GET /applications/@me: the bot's own application (bot token).
pub async fn me(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let app = load_app(&state, user.id).await?.ok_or(ApiError::NotFound("Application"))?;
    Ok(Json(app.full_json(&state).await?))
}

/// GET /applications/{id}: everything for the owner and bot; public info for everyone else.
pub async fn get(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    let app = load_app(&state, id(&app_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.owner_id == user.id || app.id == user.id {
        return Ok(Json(app.full_json(&state).await?));
    }
    let mut v = app.public_json();
    v["bot"] = serde_json::to_value(models::load_user(&state.db, app.id).await?).unwrap();
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct EditApp {
    name: Option<String>,
    description: Option<String>,
    #[serde(default, deserialize_with = "models::double_option")]
    icon_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "models::double_option", alias = "interactions_endpoint_url")]
    interactions_url: Option<Option<String>>,
    bot_public: Option<bool>,
    flags: Option<u32>,
    /// Permission bits, as a string or number.
    default_permissions: Option<Value>,
    redirect_uris: Option<Vec<String>>,
}

pub fn parse_bits(v: &Value) -> ApiResult<u64> {
    match v {
        Value::String(s) => s.trim().parse().map_err(|_| ApiError::bad("Bad permission bits.")),
        Value::Number(n) => n.as_u64().ok_or_else(|| ApiError::bad("Bad permission bits.")),
        Value::Null => Ok(0),
        _ => Err(ApiError::bad("Bad permission bits.")),
    }
}

fn clean_url(u: &str, what: &str) -> ApiResult<String> {
    let u = u.trim();
    let ok = (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 512 && !u.chars().any(char::is_whitespace);
    if !ok {
        return Err(ApiError::bad(format!("The {what} must be a full http(s) link.")));
    }
    Ok(u.to_owned())
}

pub async fn edit(
    State(state): State<AppState>,
    user: AuthUser,
    Path(app_id): Path<String>,
    Json(body): Json<EditApp>,
) -> ApiResult<Json<Value>> {
    let app = owned(&state, &user, id(&app_id)?).await?;
    let name = match &body.name {
        Some(n) => clean_app_name(n)?,
        None => app.name.clone(),
    };
    let description = body.description.clone().map(|d| d.chars().take(400).collect::<String>()).unwrap_or(app.description.clone());
    let icon = match &body.icon_url {
        Some(Some(i)) if i.starts_with("/api/v1/attachments/") && i.len() <= 255 => Some(i.clone()),
        Some(Some(i)) if i.trim().is_empty() => None,
        Some(Some(_)) => return Err(ApiError::bad("Upload the icon image first.")),
        Some(None) => None,
        None => app.icon_url.clone(),
    };
    let interactions_url = match &body.interactions_url {
        Some(Some(u)) if !u.trim().is_empty() => {
            let u = clean_url(u, "interactions endpoint")?;
            if app.interactions_url.as_deref() != Some(u.as_str()) {
                // Like Discord: the endpoint must answer a signed PING before it's saved.
                super::interactions::verify_endpoint(&state, &app, &u).await?;
            }
            Some(u)
        }
        Some(_) => None,
        None => app.interactions_url.clone(),
    };
    let flags = match body.flags {
        Some(f) => (app.flags & !EDITABLE_FLAGS) | (f & EDITABLE_FLAGS),
        None => app.flags,
    };
    let default_permissions = match &body.default_permissions {
        Some(v) => parse_bits(v)? & perms::ALL,
        None => app.default_permissions,
    };
    let redirect_uris = match &body.redirect_uris {
        Some(list) => {
            if list.len() > 10 {
                return Err(ApiError::bad("Up to 10 redirect links."));
            }
            let cleaned: Vec<String> = list.iter().map(|u| clean_url(u, "redirect link")).collect::<Result<_, _>>()?;
            Some(serde_json::to_string(&cleaned).unwrap())
        }
        None => app.redirect_uris.clone(),
    };
    sqlx::query(
        "UPDATE applications SET name = ?, description = ?, icon_url = ?, interactions_url = ?, bot_public = ?, flags = ?, \
         default_permissions = ?, redirect_uris = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(&description)
    .bind(&icon)
    .bind(&interactions_url)
    .bind(body.bot_public.unwrap_or(app.bot_public))
    .bind(flags)
    .bind(default_permissions)
    .bind(&redirect_uris)
    .bind(app.id)
    .execute(&state.db)
    .await?;
    // The bot's profile follows the app's name and icon.
    sqlx::query("UPDATE users SET display_name = ?, avatar_url = ? WHERE id = ?")
        .bind(&name)
        .bind(&icon)
        .bind(app.id)
        .execute(&state.db)
        .await?;
    if let Some(u) = models::load_user(&state.db, app.id).await? {
        if let Ok(audience) = models::presence_audience(&state.db, app.id).await {
            state.gateway.dispatch(Target::Users(audience), "USER_UPDATE", &u);
        }
    }
    let app = load_app(&state, app.id).await?.ok_or(ApiError::NotFound("Application"))?;
    Ok(Json(app.full_json(&state).await?))
}

/// POST /applications/{id}/bot/reset: a new bot token, shown once. The old one stops working and
/// the bot is disconnected.
pub async fn reset_token(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    let app = owned(&state, &user, id(&app_id)?).await?;
    let (token, hash) = crate::auth::new_bot_token(app.id);
    sqlx::query("UPDATE applications SET bot_token_hash = ? WHERE id = ?")
        .bind(hash)
        .bind(app.id)
        .execute(&state.db)
        .await?;
    state.gateway.dispatch(Target::Users(vec![app.id]), "SESSION_INVALIDATE", json!({}));
    Ok(Json(json!({ "token": token })))
}

pub async fn remove(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<StatusCode> {
    let app = owned(&state, &user, id(&app_id)?).await?;
    let servers: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ?")
        .bind(app.id)
        .fetch_all(&state.db)
        .await?;
    for (sid,) in servers {
        remove_from_server(&state, sid, app.id, Some(user.id)).await?;
    }
    state.gateway.dispatch(Target::Users(vec![app.id]), "SESSION_INVALIDATE", json!({}));
    // Messages the bot sent stay (like a deleted account); the bot user is kept as their author but
    // marked banned so it can never be used again.
    sqlx::query("DELETE FROM applications WHERE id = ?").bind(app.id).execute(&state.db).await?;
    sqlx::query("UPDATE users SET banned = TRUE, ban_reason = 'App deleted' WHERE id = ? AND bot")
        .bind(app.id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Commands

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOption {
    #[serde(rename = "type")]
    pub kind: u8,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<CommandOption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_types: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub autocomplete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub value: Value,
}

#[derive(Deserialize)]
pub struct CommandInput {
    pub name: String,
    #[serde(rename = "type", default = "one")]
    pub kind: u8,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub options: Vec<CommandOption>,
    #[serde(default)]
    pub default_member_permissions: Option<Value>,
    #[serde(default)]
    pub dm_permission: Option<bool>,
    #[serde(default)]
    pub nsfw: bool,
    /// Ignored (Discord sends ids in bulk overwrites).
    #[serde(default)]
    #[allow(dead_code)]
    pub id: Option<String>,
}

fn one() -> u8 {
    1
}

pub mod option_type {
    pub const SUB_COMMAND: u8 = 1;
    pub const SUB_COMMAND_GROUP: u8 = 2;
    pub const STRING: u8 = 3;
    pub const INTEGER: u8 = 4;
    pub const BOOLEAN: u8 = 5;
    pub const USER: u8 = 6;
    pub const CHANNEL: u8 = 7;
    pub const ROLE: u8 = 8;
    pub const MENTIONABLE: u8 = 9;
    pub const NUMBER: u8 = 10;
    pub const ATTACHMENT: u8 = 11;
}

/// Lowercase letters, numbers, - and _ (any script), 1 to 32 characters.
fn valid_chat_name(n: &str) -> bool {
    let len = n.chars().count();
    (1..=32).contains(&len)
        && n.chars().all(|c| c == '-' || c == '_' || c.is_numeric() || (c.is_alphabetic() && !c.is_uppercase()))
}

fn check_options(opts: &[CommandOption], depth: u8) -> ApiResult<()> {
    use option_type::*;
    if opts.len() > 25 {
        return Err(ApiError::bad("Commands can have up to 25 options."));
    }
    let mut seen = std::collections::HashSet::new();
    let mut optional_seen = false;
    for o in opts {
        if !valid_chat_name(&o.name) {
            return Err(ApiError::bad(format!("Option name \"{}\" must be 1-32 lowercase letters, numbers, - or _.", o.name)));
        }
        if !seen.insert(o.name.as_str()) {
            return Err(ApiError::bad(format!("Two options are named \"{}\".", o.name)));
        }
        if !(1..=100).contains(&o.description.chars().count()) {
            return Err(ApiError::bad(format!("Option \"{}\" needs a description up to 100 characters.", o.name)));
        }
        if !(SUB_COMMAND..=ATTACHMENT).contains(&o.kind) {
            return Err(ApiError::bad(format!("Option \"{}\" has an unknown type.", o.name)));
        }
        match o.kind {
            SUB_COMMAND_GROUP => {
                if depth > 0 {
                    return Err(ApiError::bad("Subcommand groups can only be at the top level."));
                }
                if o.options.is_empty() || o.options.iter().any(|s| s.kind != SUB_COMMAND) {
                    return Err(ApiError::bad("Subcommand groups must contain subcommands."));
                }
                check_options(&o.options, depth + 1)?;
            }
            SUB_COMMAND => {
                if depth > 1 {
                    return Err(ApiError::bad("Subcommands can't be nested that deep."));
                }
                if o.options.iter().any(|s| s.kind <= SUB_COMMAND_GROUP) {
                    return Err(ApiError::bad("Subcommands can't contain subcommands."));
                }
                check_options(&o.options, 2)?;
            }
            _ => {
                if !o.options.is_empty() {
                    return Err(ApiError::bad(format!("Option \"{}\" can't have sub-options.", o.name)));
                }
                if o.required && optional_seen {
                    return Err(ApiError::bad("Required options must come before optional ones."));
                }
                optional_seen |= !o.required;
                if o.choices.len() > 25 {
                    return Err(ApiError::bad("Up to 25 choices per option."));
                }
                if !o.choices.is_empty() && !matches!(o.kind, STRING | INTEGER | NUMBER) {
                    return Err(ApiError::bad("Only text and number options can have choices."));
                }
                if !o.choices.is_empty() && o.autocomplete {
                    return Err(ApiError::bad("An option can't have both choices and autocomplete."));
                }
                for c in &o.choices {
                    if !(1..=100).contains(&c.name.chars().count()) {
                        return Err(ApiError::bad("Choice names are 1 to 100 characters."));
                    }
                    let ok = match o.kind {
                        STRING => c.value.as_str().is_some_and(|s| s.chars().count() <= 100),
                        INTEGER => c.value.as_i64().is_some(),
                        _ => c.value.as_f64().is_some(),
                    };
                    if !ok {
                        return Err(ApiError::bad(format!("A choice of \"{}\" has the wrong kind of value.", o.name)));
                    }
                }
            }
        }
    }
    // A command either has subcommands or plain options, not both.
    let subs = opts.iter().filter(|o| o.kind <= SUB_COMMAND_GROUP).count();
    if subs > 0 && subs != opts.len() {
        return Err(ApiError::bad("Don't mix subcommands with other options."));
    }
    Ok(())
}

pub struct CleanCommand {
    pub kind: u8,
    pub name: String,
    pub description: String,
    pub options: Option<String>,
    pub default_member_permissions: Option<u64>,
    pub dm_permission: bool,
    pub nsfw: bool,
}

pub fn clean_command(c: CommandInput) -> ApiResult<CleanCommand> {
    let name = c.name.trim().to_owned();
    match c.kind {
        1 => {
            if !valid_chat_name(&name) {
                return Err(ApiError::bad("Slash command names are 1-32 lowercase letters, numbers, - or _."));
            }
            if !(1..=100).contains(&c.description.chars().count()) {
                return Err(ApiError::bad(format!("/{name} needs a description up to 100 characters.")));
            }
            check_options(&c.options, 0)?;
        }
        2 | 3 => {
            if !(1..=32).contains(&name.chars().count()) {
                return Err(ApiError::bad("Command names are 1 to 32 characters."));
            }
            if !c.options.is_empty() {
                return Err(ApiError::bad("User and message commands don't take options."));
            }
        }
        _ => return Err(ApiError::bad("Command type must be 1 (slash), 2 (user), or 3 (message).")),
    }
    let dmp = match &c.default_member_permissions {
        None | Some(Value::Null) => None,
        Some(v) => Some(parse_bits(v)? & perms::ALL),
    };
    Ok(CleanCommand {
        kind: c.kind,
        name,
        description: if c.kind == 1 { c.description.trim().to_owned() } else { String::new() },
        options: (!c.options.is_empty()).then(|| serde_json::to_string(&c.options).unwrap()),
        default_member_permissions: dmp,
        dm_permission: c.dm_permission.unwrap_or(true),
        nsfw: c.nsfw,
    })
}

#[derive(sqlx::FromRow, Clone)]
pub struct CommandRow {
    pub id: u64,
    pub application_id: u64,
    pub server_id: u64,
    #[sqlx(rename = "type")]
    pub kind: u8,
    pub name: String,
    pub description: String,
    pub options: Option<String>,
    pub default_member_permissions: Option<u64>,
    pub dm_permission: bool,
    pub nsfw: bool,
    pub version: u64,
}

pub const COMMAND_COLS: &str =
    "id, application_id, server_id, type, name, description, options, default_member_permissions, dm_permission, nsfw, version";

impl CommandRow {
    pub fn json(&self) -> Value {
        let mut v = json!({
            "id": self.id.to_string(),
            "application_id": self.application_id.to_string(),
            "type": self.kind,
            "name": self.name,
            "description": self.description,
            "options": self.options.as_deref().and_then(|o| serde_json::from_str::<Value>(o).ok()).unwrap_or_else(|| json!([])),
            "default_member_permissions": self.default_member_permissions.map(|p| p.to_string()),
            "dm_permission": self.dm_permission,
            "contexts": if self.dm_permission { json!([0, 1, 2]) } else { json!([0]) },
            "integration_types": [0],
            "nsfw": self.nsfw,
            "version": self.version.to_string(),
        });
        if self.server_id != 0 {
            v["guild_id"] = json!(self.server_id.to_string());
        }
        v
    }

    /// Can someone with these channel permissions see and use it?
    pub fn allowed(&self, p: u64) -> bool {
        match self.default_member_permissions {
            None => true,
            Some(0) => p & perms::ADMINISTRATOR != 0,
            Some(bits) => p & perms::ADMINISTRATOR != 0 || p & bits == bits,
        }
    }

    pub fn parsed_options(&self) -> Vec<CommandOption> {
        self.options.as_deref().and_then(|o| serde_json::from_str(o).ok()).unwrap_or_default()
    }
}

/// Server commands need the app to be in that server.
async fn command_scope(state: &AppState, user: &AuthUser, app_id: &str, server_id: Option<&str>) -> ApiResult<(AppRow, u64)> {
    let app = manageable(state, user, id(app_id)?).await?;
    let sid = match server_id {
        Some(s) => {
            let sid = id(s)?;
            let installed: Option<(u64,)> = sqlx::query_as("SELECT server_id FROM app_installs WHERE application_id = ? AND server_id = ?")
                .bind(app.id)
                .bind(sid)
                .fetch_optional(&state.db)
                .await?;
            if installed.is_none() {
                return Err(ApiError::forbidden("Add the app to that server first."));
            }
            sid
        }
        None => 0,
    };
    Ok((app, sid))
}

async fn list_commands_in(state: &AppState, app_id: u64, sid: u64) -> ApiResult<Vec<CommandRow>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {COMMAND_COLS} FROM application_commands WHERE application_id = ? AND server_id = ? ORDER BY type, name"
    ))
    .bind(app_id)
    .bind(sid)
    .fetch_all(&state.db)
    .await?)
}

async fn load_command(state: &AppState, app_id: u64, sid: u64, cmd_id: u64) -> ApiResult<CommandRow> {
    sqlx::query_as(&format!("SELECT {COMMAND_COLS} FROM application_commands WHERE id = ? AND application_id = ? AND server_id = ?"))
        .bind(cmd_id)
        .bind(app_id)
        .bind(sid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Command"))
}

/// Tell clients in the affected place that the command list changed.
fn commands_changed(state: &AppState, app_id: u64, sid: u64) {
    let target = if sid == 0 {
        // Global commands: every server the app is in. Clients refetch lazily.
        None
    } else {
        Some(Target::Server(sid))
    };
    let data = json!({ "application_id": app_id.to_string(), "guild_id": (sid != 0).then(|| sid.to_string()) });
    match target {
        Some(t) => state.gateway.dispatch(t, "APPLICATION_COMMAND_PERMISSIONS_UPDATE", data),
        None => {
            let state = state.clone();
            tokio::spawn(async move {
                let servers: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM app_installs WHERE application_id = ?")
                    .bind(app_id)
                    .fetch_all(&state.db)
                    .await
                    .unwrap_or_default();
                for (s,) in servers {
                    state.gateway.dispatch(Target::Server(s), "APPLICATION_COMMAND_PERMISSIONS_UPDATE", data.clone());
                }
            });
        }
    }
}

async fn upsert(state: &AppState, app_id: u64, sid: u64, c: CleanCommand) -> ApiResult<(CommandRow, bool)> {
    let existing: Option<(u64,)> = sqlx::query_as("SELECT id FROM application_commands WHERE application_id = ? AND server_id = ? AND type = ? AND name = ?")
        .bind(app_id)
        .bind(sid)
        .bind(c.kind)
        .bind(&c.name)
        .fetch_optional(&state.db)
        .await?;
    let version = state.id();
    let (cid, created) = match existing {
        Some((cid,)) => {
            sqlx::query(
                "UPDATE application_commands SET description = ?, options = ?, default_member_permissions = ?, dm_permission = ?, nsfw = ?, version = ? WHERE id = ?",
            )
            .bind(&c.description)
            .bind(&c.options)
            .bind(c.default_member_permissions)
            .bind(c.dm_permission)
            .bind(c.nsfw)
            .bind(version)
            .bind(cid)
            .execute(&state.db)
            .await?;
            (cid, false)
        }
        None => {
            let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM application_commands WHERE application_id = ? AND server_id = ? AND type = ?")
                .bind(app_id)
                .bind(sid)
                .bind(c.kind)
                .fetch_one(&state.db)
                .await?;
            let max = if c.kind == 1 { MAX_GLOBAL_COMMANDS } else { MAX_CONTEXT_COMMANDS };
            if count >= max {
                return Err(ApiError::bad(format!("An app can have up to {max} commands of this type here.")));
            }
            let cid = state.id();
            sqlx::query(
                "INSERT INTO application_commands (id, application_id, server_id, type, name, description, options, default_member_permissions, dm_permission, nsfw, version) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(cid)
            .bind(app_id)
            .bind(sid)
            .bind(c.kind)
            .bind(&c.name)
            .bind(&c.description)
            .bind(&c.options)
            .bind(c.default_member_permissions)
            .bind(c.dm_permission)
            .bind(c.nsfw)
            .bind(version)
            .execute(&state.db)
            .await?;
            (cid, true)
        }
    };
    Ok((load_command(state, app_id, sid, cid).await?, created))
}

async fn do_list(state: AppState, user: AuthUser, app_id: String, sid: Option<String>) -> ApiResult<Json<Vec<Value>>> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    Ok(Json(list_commands_in(&state, app.id, sid).await?.iter().map(CommandRow::json).collect()))
}

async fn do_create(state: AppState, user: AuthUser, app_id: String, sid: Option<String>, body: CommandInput) -> ApiResult<(StatusCode, Json<Value>)> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    let (row, created) = upsert(&state, app.id, sid, clean_command(body)?).await?;
    commands_changed(&state, app.id, sid);
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK }, Json(row.json())))
}

async fn do_overwrite(state: AppState, user: AuthUser, app_id: String, sid: Option<String>, body: Vec<CommandInput>) -> ApiResult<Json<Vec<Value>>> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    if body.len() > (MAX_GLOBAL_COMMANDS + 2 * MAX_CONTEXT_COMMANDS) as usize {
        return Err(ApiError::bad("Too many commands."));
    }
    let cleaned: Vec<CleanCommand> = body.into_iter().map(clean_command).collect::<Result<_, _>>()?;
    let mut names = std::collections::HashSet::new();
    for c in &cleaned {
        if !names.insert((c.kind, c.name.clone())) {
            return Err(ApiError::bad(format!("Two commands are named \"{}\".", c.name)));
        }
    }
    // Remove the ones not in the new list first, so limits count the new set.
    for old in list_commands_in(&state, app.id, sid).await? {
        if !names.contains(&(old.kind, old.name.clone())) {
            sqlx::query("DELETE FROM application_commands WHERE id = ?").bind(old.id).execute(&state.db).await?;
        }
    }
    let mut out = Vec::new();
    for c in cleaned {
        out.push(upsert(&state, app.id, sid, c).await?.0.json());
    }
    commands_changed(&state, app.id, sid);
    Ok(Json(out))
}

async fn do_get(state: AppState, user: AuthUser, app_id: String, sid: Option<String>, cmd: String) -> ApiResult<Json<Value>> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    Ok(Json(load_command(&state, app.id, sid, id(&cmd)?).await?.json()))
}

#[derive(Deserialize)]
pub struct CommandPatch {
    name: Option<String>,
    description: Option<String>,
    options: Option<Vec<CommandOption>>,
    #[serde(default, deserialize_with = "models::double_option")]
    default_member_permissions: Option<Option<Value>>,
    dm_permission: Option<bool>,
    nsfw: Option<bool>,
}

async fn do_patch(state: AppState, user: AuthUser, app_id: String, sid: Option<String>, cmd: String, body: CommandPatch) -> ApiResult<Json<Value>> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    let old = load_command(&state, app.id, sid, id(&cmd)?).await?;
    let merged = CommandInput {
        name: body.name.unwrap_or(old.name.clone()),
        kind: old.kind,
        description: body.description.unwrap_or(old.description.clone()),
        options: body.options.unwrap_or_else(|| old.parsed_options()),
        default_member_permissions: match body.default_member_permissions {
            Some(v) => v,
            None => old.default_member_permissions.map(|p| json!(p.to_string())),
        },
        dm_permission: Some(body.dm_permission.unwrap_or(old.dm_permission)),
        nsfw: body.nsfw.unwrap_or(old.nsfw),
        id: None,
    };
    let c = clean_command(merged)?;
    if c.name != old.name {
        let clash: Option<(u64,)> = sqlx::query_as("SELECT id FROM application_commands WHERE application_id = ? AND server_id = ? AND type = ? AND name = ?")
            .bind(app.id)
            .bind(sid)
            .bind(c.kind)
            .bind(&c.name)
            .fetch_optional(&state.db)
            .await?;
        if clash.is_some() {
            return Err(ApiError::Conflict(format!("There's already a command named \"{}\".", c.name)));
        }
    }
    sqlx::query(
        "UPDATE application_commands SET name = ?, description = ?, options = ?, default_member_permissions = ?, dm_permission = ?, nsfw = ?, version = ? WHERE id = ?",
    )
    .bind(&c.name)
    .bind(&c.description)
    .bind(&c.options)
    .bind(c.default_member_permissions)
    .bind(c.dm_permission)
    .bind(c.nsfw)
    .bind(state.id())
    .bind(old.id)
    .execute(&state.db)
    .await?;
    commands_changed(&state, app.id, sid);
    Ok(Json(load_command(&state, app.id, sid, old.id).await?.json()))
}

async fn do_delete(state: AppState, user: AuthUser, app_id: String, sid: Option<String>, cmd: String) -> ApiResult<StatusCode> {
    let (app, sid) = command_scope(&state, &user, &app_id, sid.as_deref()).await?;
    let old = load_command(&state, app.id, sid, id(&cmd)?).await?;
    sqlx::query("DELETE FROM application_commands WHERE id = ?").bind(old.id).execute(&state.db).await?;
    commands_changed(&state, app.id, sid);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn global_list(State(s): State<AppState>, u: AuthUser, Path(a): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    do_list(s, u, a, None).await
}
pub async fn global_create(State(s): State<AppState>, u: AuthUser, Path(a): Path<String>, Json(b): Json<CommandInput>) -> ApiResult<(StatusCode, Json<Value>)> {
    do_create(s, u, a, None, b).await
}
pub async fn global_overwrite(State(s): State<AppState>, u: AuthUser, Path(a): Path<String>, Json(b): Json<Vec<CommandInput>>) -> ApiResult<Json<Vec<Value>>> {
    do_overwrite(s, u, a, None, b).await
}
pub async fn global_get(State(s): State<AppState>, u: AuthUser, Path((a, c)): Path<(String, String)>) -> ApiResult<Json<Value>> {
    do_get(s, u, a, None, c).await
}
pub async fn global_patch(State(s): State<AppState>, u: AuthUser, Path((a, c)): Path<(String, String)>, Json(b): Json<CommandPatch>) -> ApiResult<Json<Value>> {
    do_patch(s, u, a, None, c, b).await
}
pub async fn global_delete(State(s): State<AppState>, u: AuthUser, Path((a, c)): Path<(String, String)>) -> ApiResult<StatusCode> {
    do_delete(s, u, a, None, c).await
}
pub async fn server_list(State(s): State<AppState>, u: AuthUser, Path((a, g)): Path<(String, String)>) -> ApiResult<Json<Vec<Value>>> {
    do_list(s, u, a, Some(g)).await
}
pub async fn server_create(State(s): State<AppState>, u: AuthUser, Path((a, g)): Path<(String, String)>, Json(b): Json<CommandInput>) -> ApiResult<(StatusCode, Json<Value>)> {
    do_create(s, u, a, Some(g), b).await
}
pub async fn server_overwrite(State(s): State<AppState>, u: AuthUser, Path((a, g)): Path<(String, String)>, Json(b): Json<Vec<CommandInput>>) -> ApiResult<Json<Vec<Value>>> {
    do_overwrite(s, u, a, Some(g), b).await
}
pub async fn server_get(State(s): State<AppState>, u: AuthUser, Path((a, g, c)): Path<(String, String, String)>) -> ApiResult<Json<Value>> {
    do_get(s, u, a, Some(g), c).await
}
pub async fn server_patch(State(s): State<AppState>, u: AuthUser, Path((a, g, c)): Path<(String, String, String)>, Json(b): Json<CommandPatch>) -> ApiResult<Json<Value>> {
    do_patch(s, u, a, Some(g), c, b).await
}
pub async fn server_delete(State(s): State<AppState>, u: AuthUser, Path((a, g, c)): Path<(String, String, String)>) -> ApiResult<StatusCode> {
    do_delete(s, u, a, Some(g), c).await
}

/// Apps whose commands someone can use in a channel: apps added to the server, or bots in the DM.
pub async fn apps_in_channel(state: &AppState, ch: &models::Channel) -> ApiResult<Vec<u64>> {
    let rows: Vec<(u64,)> = match ch.server_id {
        Some(sid) => {
            sqlx::query_as("SELECT application_id FROM app_installs WHERE server_id = ?")
                .bind(sid)
                .fetch_all(&state.db)
                .await?
        }
        None => {
            sqlx::query_as("SELECT a.id FROM channel_recipients r JOIN applications a ON a.id = r.user_id WHERE r.channel_id = ?")
                .bind(ch.id)
                .fetch_all(&state.db)
                .await?
        }
    };
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Commands this person can use in this channel.
pub async fn commands_for(state: &AppState, ch: &models::Channel, p: u64) -> ApiResult<Vec<CommandRow>> {
    let apps = apps_in_channel(state, ch).await?;
    let mut out = Vec::new();
    for app in apps {
        let rows: Vec<CommandRow> = sqlx::query_as(&format!(
            "SELECT {COMMAND_COLS} FROM application_commands WHERE application_id = ? AND (server_id = 0 OR server_id = ?) ORDER BY type, name"
        ))
        .bind(app)
        .bind(ch.server_id.unwrap_or(u64::MAX))
        .fetch_all(&state.db)
        .await?;
        for r in rows {
            if ch.server_id.is_none() && !r.dm_permission {
                continue;
            }
            if ch.server_id.is_some() && !r.allowed(p) {
                continue;
            }
            out.push(r);
        }
    }
    Ok(out)
}

/// GET /channels/{id}/application-commands: what the "/" menu and the Apps menus offer here.
pub async fn channel_commands(State(state): State<AppState>, user: AuthUser, Path(channel_id): Path<String>) -> ApiResult<Json<Value>> {
    let (ch, p) = super::channels::visible_channel(&state, id(&channel_id)?, user.id).await?;
    let cmds = commands_for(&state, &ch, p).await?;
    let mut app_ids: Vec<u64> = cmds.iter().map(|c| c.application_id).collect();
    app_ids.sort_unstable();
    app_ids.dedup();
    let mut apps = Vec::new();
    for a in app_ids {
        if let Some(app) = load_app(&state, a).await? {
            let mut v = app.public_json();
            v["bot"] = serde_json::to_value(models::load_user(&state.db, a).await?).unwrap();
            apps.push(v);
        }
    }
    Ok(Json(json!({
        "applications": apps,
        "application_commands": cmds.iter().map(CommandRow::json).collect::<Vec<_>>(),
    })))
}

// ---------------------------------------------------------------------------------------------
// Adding an app to a server (OAuth2 bot authorization)

#[derive(Deserialize)]
pub struct AuthorizeQuery {
    client_id: String,
    #[serde(default)]
    scope: String,
    permissions: Option<String>,
}

/// Scopes this flow understands.
fn parse_scopes(s: &str) -> ApiResult<Vec<&str>> {
    let scopes: Vec<&str> = s.split([' ', '+', ',']).filter(|x| !x.is_empty()).collect();
    if scopes.is_empty() {
        return Ok(vec!["bot", "applications.commands"]);
    }
    for sc in &scopes {
        if !matches!(*sc, "bot" | "applications.commands") {
            return Err(ApiError::bad(format!("The \"{sc}\" scope isn't supported here.")));
        }
    }
    Ok(scopes)
}

/// GET /oauth2/authorize: what the "Add app" page needs: the app, the permissions it asks for, and
/// the servers you can add it to.
pub async fn authorize_info(State(state): State<AppState>, user: AuthUser, Query(q): Query<AuthorizeQuery>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let app = load_app(&state, id(&q.client_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    let scopes = parse_scopes(&q.scope)?;
    if !app.bot_public && app.owner_id != user.id {
        return Err(ApiError::forbidden("Only this app's owner can add it right now."));
    }
    let asked = match q.permissions.as_deref() {
        Some(p) => p.parse::<u64>().map_err(|_| ApiError::bad("Bad permissions."))? & perms::ALL,
        None => app.default_permissions,
    };
    let rows: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at")
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    let mut servers = Vec::new();
    for (sid,) in rows {
        let p = perms::server_perms(&state.db, sid, user.id).await?.unwrap_or(0);
        if p & (perms::MANAGE_SERVER | perms::ADMINISTRATOR) == 0 {
            continue;
        }
        if let Some(s) = models::load_server(&state.db, sid).await? {
            let installed: Option<(u64,)> = sqlx::query_as("SELECT server_id FROM app_installs WHERE application_id = ? AND server_id = ?")
                .bind(app.id)
                .bind(sid)
                .fetch_optional(&state.db)
                .await?;
            servers.push(json!({
                "id": s.id.to_string(), "name": s.name, "icon_url": s.icon_url,
                "permissions": p.to_string(), "installed": installed.is_some(),
            }));
        }
    }
    let mut a = app.public_json();
    a["bot"] = serde_json::to_value(models::load_user(&state.db, app.id).await?).unwrap();
    Ok(Json(json!({
        "application": a,
        "scopes": scopes,
        "permissions": asked.to_string(),
        "servers": servers,
    })))
}

#[derive(Deserialize)]
pub struct AuthorizeBody {
    client_id: String,
    #[serde(default)]
    scope: String,
    permissions: Option<Value>,
    #[serde(alias = "guild_id")]
    server_id: String,
}

/// POST /oauth2/authorize: add the app (and its bot, with a role holding the permissions) to a server.
pub async fn authorize(State(state): State<AppState>, user: AuthUser, Json(body): Json<AuthorizeBody>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let app = load_app(&state, id(&body.client_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    if !app.bot_public && app.owner_id != user.id {
        return Err(ApiError::forbidden("Only this app's owner can add it right now."));
    }
    let scopes = parse_scopes(&body.scope)?;
    let sid = id(&body.server_id)?;
    let mine = perms::server_perms(&state.db, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    perms::require(mine, perms::MANAGE_SERVER, "add apps to this server")?;
    let banned: Option<(u64,)> = sqlx::query_as("SELECT user_id FROM bans WHERE server_id = ? AND user_id = ?")
        .bind(sid)
        .bind(app.id)
        .fetch_optional(&state.db)
        .await?;
    if banned.is_some() {
        return Err(ApiError::forbidden("This bot is banned from the server. Unban it first."));
    }
    // You can only hand out permissions you have yourself.
    let asked = match &body.permissions {
        Some(v) => parse_bits(v)? & perms::ALL,
        None => app.default_permissions,
    };
    let granted = if mine & perms::ADMINISTRATOR != 0 { asked } else { asked & mine };
    sqlx::query("INSERT INTO app_installs (application_id, server_id, added_by, scopes) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE scopes = VALUES(scopes)")
        .bind(app.id)
        .bind(sid)
        .bind(user.id)
        .bind(scopes.join(" "))
        .execute(&state.db)
        .await?;
    let mut bot_added = false;
    if scopes.contains(&"bot") {
        let already: Option<(u64,)> = sqlx::query_as("SELECT user_id FROM members WHERE server_id = ? AND user_id = ?")
            .bind(sid)
            .bind(app.id)
            .fetch_optional(&state.db)
            .await?;
        if already.is_none() {
            sqlx::query("INSERT INTO members (server_id, user_id) VALUES (?, ?)")
                .bind(sid)
                .bind(app.id)
                .execute(&state.db)
                .await?;
            bot_added = true;
            if granted != 0 {
                let rid = state.id();
                sqlx::query("INSERT INTO roles (id, server_id, name, permissions, position, bot_id) VALUES (?, ?, ?, ?, 1, ?)")
                    .bind(rid)
                    .bind(sid)
                    .bind(&app.name)
                    .bind(granted)
                    .bind(app.id)
                    .execute(&state.db)
                    .await?;
                sqlx::query("INSERT INTO member_roles (server_id, user_id, role_id) VALUES (?, ?, ?)")
                    .bind(sid)
                    .bind(app.id)
                    .bind(rid)
                    .execute(&state.db)
                    .await?;
                let role: Option<models::Role> = sqlx::query_as(&format!("SELECT {} FROM roles WHERE id = ?", models::ROLE_COLS))
                    .bind(rid)
                    .fetch_optional(&state.db)
                    .await?;
                if let Some(role) = role {
                    state.gateway.dispatch(Target::Server(sid), "ROLE_CREATE", &role);
                }
            }
            let member = models::load_member(&state.db, sid, app.id).await?;
            state.gateway.dispatch(Target::Server(sid), "MEMBER_ADD", &member);
            if let Some(payload) = server_payload(&state, sid, app.id).await? {
                state.gateway.dispatch(Target::Users(vec![app.id]), "SERVER_CREATE", &payload);
            }
        }
    }
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "bot_add",
        Some(app.id),
        None,
        json!({ "name": app.name, "permissions": granted.to_string(), "scopes": scopes }),
    )
    .await;
    commands_changed(&state, app.id, sid);
    Ok(Json(json!({ "ok": true, "server_id": sid.to_string(), "bot_added": bot_added, "permissions": granted.to_string() })))
}

/// GET /servers/{id}/integrations: apps added to the server.
pub async fn integrations(State(state): State<AppState>, user: AuthUser, Path(server_id): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    let p = super::servers::member_perms(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_SERVER, "manage apps")?;
    let rows: Vec<(u64, Option<u64>, String, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as("SELECT application_id, added_by, scopes, created_at FROM app_installs WHERE server_id = ? ORDER BY created_at")
            .bind(sid)
            .fetch_all(&state.db)
            .await?;
    let mut out = Vec::new();
    for (aid, added_by, scopes, at) in rows {
        let Some(app) = load_app(&state, aid).await? else { continue };
        let mut a = app.public_json();
        a["bot"] = serde_json::to_value(models::load_user(&state.db, aid).await?).unwrap();
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM application_commands WHERE application_id = ? AND (server_id = 0 OR server_id = ?)")
            .bind(aid)
            .bind(sid)
            .fetch_one(&state.db)
            .await?;
        out.push(json!({
            "id": aid.to_string(),
            "type": "phoenix",
            "application": a,
            "scopes": scopes.split(' ').filter(|s| !s.is_empty()).collect::<Vec<_>>(),
            "user": match added_by { Some(u) => serde_json::to_value(models::load_user(&state.db, u).await?).unwrap(), None => Value::Null },
            "command_count": count,
            "added_at": at,
        }));
    }
    Ok(Json(out))
}

/// Take an app out of a server: its bot leaves, its role and server commands go away.
pub async fn remove_from_server(state: &AppState, sid: u64, app_id: u64, actor: Option<u64>) -> ApiResult<()> {
    sqlx::query("DELETE FROM app_installs WHERE application_id = ? AND server_id = ?")
        .bind(app_id)
        .bind(sid)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM application_commands WHERE application_id = ? AND server_id = ?")
        .bind(app_id)
        .bind(sid)
        .execute(&state.db)
        .await?;
    let member = models::load_member(&state.db, sid, app_id).await?;
    let removed = sqlx::query("DELETE FROM members WHERE server_id = ? AND user_id = ?")
        .bind(sid)
        .bind(app_id)
        .execute(&state.db)
        .await?
        .rows_affected();
    let roles: Vec<(u64,)> = sqlx::query_as("SELECT id FROM roles WHERE server_id = ? AND bot_id = ?")
        .bind(sid)
        .bind(app_id)
        .fetch_all(&state.db)
        .await?;
    for (rid,) in roles {
        sqlx::query("DELETE FROM roles WHERE id = ?").bind(rid).execute(&state.db).await?;
        state.gateway.dispatch(Target::Server(sid), "ROLE_DELETE", json!({ "server_id": sid.to_string(), "role_id": rid.to_string() }));
    }
    if removed > 0 {
        state.gateway.dispatch(
            Target::Server(sid),
            "MEMBER_REMOVE",
            json!({ "server_id": sid.to_string(), "user": member.map(|m| m.user) }),
        );
        state.gateway.dispatch(Target::Users(vec![app_id]), "SERVER_DELETE", json!({ "id": sid.to_string() }));
    }
    commands_changed(state, app_id, sid);
    crate::audit::log(state, sid, actor, "bot_remove", Some(app_id), None, json!({})).await;
    Ok(())
}

/// DELETE /servers/{id}/integrations/{app_id}
pub async fn remove_integration(State(state): State<AppState>, user: AuthUser, Path((server_id, app_id)): Path<(String, String)>) -> ApiResult<StatusCode> {
    let sid = id(&server_id)?;
    let aid = id(&app_id)?;
    // A bot can remove itself (leave); otherwise you need Manage Server.
    if user.id != aid {
        let p = super::servers::member_perms(&state, sid, user.id).await?;
        perms::require(p, perms::MANAGE_SERVER, "manage apps")?;
    }
    remove_from_server(&state, sid, aid, Some(user.id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether a bot's app has turned on the Message Content intent.
pub async fn has_message_content(state: &AppState, bot_id: u64) -> bool {
    let flags: Option<(u32,)> = sqlx::query_as("SELECT flags FROM applications WHERE id = ?")
        .bind(bot_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    flags.is_some_and(|(f,)| f & FLAG_MESSAGE_CONTENT != 0)
}

/// Without the Message Content intent, bots only see the text of messages that mention them, are in
/// DMs with them, or that they sent (like Discord).
pub fn redact_for_bot(msg: &mut Value, bot_id: u64) {
    let bot = bot_id.to_string();
    let own = msg["author"]["id"].as_str() == Some(bot.as_str());
    let mentioned = msg["mentions"].as_array().is_some_and(|m| m.iter().any(|u| u.as_str() == Some(bot.as_str()) || u["id"].as_str() == Some(bot.as_str())));
    let dm = msg.get("server_id").is_none_or(Value::is_null) && msg.get("guild_id").is_none_or(Value::is_null);
    if own || mentioned || dm {
        return;
    }
    msg["content"] = json!("");
    msg["embeds"] = json!([]);
    msg["attachments"] = json!([]);
    msg["components"] = json!([]);
    if let Some(p) = msg.get_mut("poll") {
        *p = Value::Null;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(v: Value) -> ApiResult<CleanCommand> {
        clean_command(serde_json::from_value(v).unwrap())
    }

    #[test]
    fn validates_commands() {
        assert!(cmd(json!({ "name": "ping", "description": "Pong!" })).is_ok());
        assert!(cmd(json!({ "name": "Ping", "description": "x" })).is_err(), "uppercase");
        assert!(cmd(json!({ "name": "ping" })).is_err(), "no description");
        assert!(cmd(json!({ "name": "Report user", "type": 2 })).is_ok());
        let sub = json!({ "name": "mod", "description": "Moderation", "options": [
            { "type": 1, "name": "warn", "description": "Warn someone", "options": [
                { "type": 6, "name": "user", "description": "Who", "required": true },
                { "type": 3, "name": "reason", "description": "Why" }
            ]},
            { "type": 2, "name": "role", "description": "Roles", "options": [
                { "type": 1, "name": "add", "description": "Add a role" }
            ]}
        ]});
        assert!(cmd(sub).is_ok());
        let mixed = json!({ "name": "x", "description": "x", "options": [
            { "type": 1, "name": "a", "description": "a" }, { "type": 3, "name": "b", "description": "b" }
        ]});
        assert!(cmd(mixed).is_err());
        let order = json!({ "name": "x", "description": "x", "options": [
            { "type": 3, "name": "a", "description": "a" }, { "type": 3, "name": "b", "description": "b", "required": true }
        ]});
        assert!(cmd(order).is_err(), "required after optional");
        let choices = json!({ "name": "x", "description": "x", "options": [
            { "type": 4, "name": "n", "description": "n", "choices": [{ "name": "one", "value": "1" }] }
        ]});
        assert!(cmd(choices).is_err(), "string value on integer option");
    }

    #[test]
    fn command_permissions() {
        let mut c = CommandRow {
            id: 1, application_id: 2, server_id: 0, kind: 1, name: "x".into(), description: "x".into(),
            options: None, default_member_permissions: None, dm_permission: true, nsfw: false, version: 1,
        };
        assert!(c.allowed(0));
        c.default_member_permissions = Some(0);
        assert!(!c.allowed(perms::MANAGE_SERVER) && c.allowed(perms::ADMINISTRATOR));
        c.default_member_permissions = Some(perms::BAN_MEMBERS);
        assert!(c.allowed(perms::BAN_MEMBERS | perms::VIEW_CHANNEL) && !c.allowed(perms::VIEW_CHANNEL));
    }

    #[test]
    fn redacts_without_intent() {
        let mut m = json!({ "content": "secret", "author": { "id": "5" }, "mentions": [], "server_id": "9", "embeds": [1] });
        redact_for_bot(&mut m, 7);
        assert_eq!(m["content"], "");
        let mut m = json!({ "content": "hi <@7>", "author": { "id": "5" }, "mentions": ["7"], "server_id": "9" });
        redact_for_bot(&mut m, 7);
        assert_eq!(m["content"], "hi <@7>");
        let mut dm = json!({ "content": "dm", "author": { "id": "5" }, "mentions": [] });
        redact_for_bot(&mut dm, 7);
        assert_eq!(dm["content"], "dm");
    }
}
