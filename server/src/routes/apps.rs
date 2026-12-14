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
pub const FLAG_PRESENCE: u32 = 1 << 12 | 1 << 13;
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
    /// Bit 0: servers can add it. Bit 1: people can add it to their account.
    pub integration_types: u8,
    pub has_secret: bool,
}

/// Where an app or command can be installed (Discord's integration types, as bits).
pub const INSTALL_SERVER: u8 = 1;
pub const INSTALL_USER: u8 = 2;
/// Where a command can be used (Discord's interaction contexts, as bits).
pub const CTX_SERVER: u8 = 1;
pub const CTX_BOT_DM: u8 = 2;
pub const CTX_PRIVATE: u8 = 4;

/// [0, 1] style lists to bits and back.
pub fn list_to_bits(list: &[u8], max: u8) -> u8 {
    list.iter().filter(|v| **v <= max).fold(0, |acc, v| acc | 1 << v)
}
pub fn bits_to_list(bits: u8) -> Vec<u8> {
    (0..8).filter(|i| bits & (1 << i) != 0).collect()
}

const APP_COLS: &str = "id, owner_id, name, description, icon_url, public_key, private_key, interactions_url, \
     bot_public, flags, default_permissions, redirect_uris, created_at, bot_token_hash IS NOT NULL AS has_token, integration_types, \
     client_secret_hash IS NOT NULL AS has_secret";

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
            "integration_types": bits_to_list(self.integration_types),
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
        let mut config = json!({});
        if self.integration_types & INSTALL_SERVER != 0 {
            config["0"] = json!({ "oauth2_install_params": v["install_params"].clone() });
        }
        if self.integration_types & INSTALL_USER != 0 {
            config["1"] = json!({ "oauth2_install_params": { "scopes": ["applications.commands"], "permissions": "0" } });
        }
        v["integration_types_config"] = config;
        v["has_client_secret"] = json!(self.has_secret);
        let (users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM user_app_installs WHERE application_id = ?")
            .bind(self.id)
            .fetch_one(&state.db)
            .await?;
        v["approximate_user_install_count"] = json!(users);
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
    /// [0] servers, [1] people's accounts, or both.
    integration_types: Option<Vec<u8>>,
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
    let integration_types = match &body.integration_types {
        Some(list) => {
            let bits = list_to_bits(list, 1);
            if bits == 0 {
                return Err(ApiError::bad("Pick where the app can be added: servers, people's accounts, or both."));
            }
            bits
        }
        None => app.integration_types,
    };
    sqlx::query(
        "UPDATE applications SET name = ?, description = ?, icon_url = ?, interactions_url = ?, bot_public = ?, flags = ?, \
         default_permissions = ?, redirect_uris = ?, integration_types = ? WHERE id = ?",
    )
    .bind(&name)
    .bind(&description)
    .bind(&icon)
    .bind(&interactions_url)
    .bind(body.bot_public.unwrap_or(app.bot_public))
    .bind(flags)
    .bind(default_permissions)
    .bind(&redirect_uris)
    .bind(integration_types)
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
    /// [0] server installs, [1] user installs. Default [0].
    #[serde(default)]
    pub integration_types: Option<Vec<u8>>,
    /// [0] servers, [1] DMs with the bot, [2] other DMs and group DMs. Default from dm_permission.
    #[serde(default)]
    pub contexts: Option<Vec<u8>>,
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
    pub integration_types: u8,
    pub contexts: u8,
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
    let integration_types = match &c.integration_types {
        Some(list) if !list.is_empty() => list_to_bits(list, 1),
        _ => INSTALL_SERVER,
    };
    if integration_types == 0 {
        return Err(ApiError::bad("integration_types can be 0 (servers) and 1 (people's accounts)."));
    }
    let contexts = match &c.contexts {
        Some(list) if !list.is_empty() => list_to_bits(list, 2),
        _ if c.dm_permission == Some(false) => CTX_SERVER,
        _ => CTX_SERVER | CTX_BOT_DM | CTX_PRIVATE,
    };
    if contexts == 0 {
        return Err(ApiError::bad("contexts can be 0 (servers), 1 (DMs with the bot) and 2 (other DMs)."));
    }
    Ok(CleanCommand {
        integration_types,
        contexts,
        kind: c.kind,
        name,
        description: if c.kind == 1 { c.description.trim().to_owned() } else { String::new() },
        options: (!c.options.is_empty()).then(|| serde_json::to_string(&c.options).unwrap()),
        default_member_permissions: dmp,
        dm_permission: contexts & (CTX_BOT_DM | CTX_PRIVATE) != 0,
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
    pub integration_types: u8,
    pub contexts: u8,
    /// Offered because the person added the app to their account (not through the server).
    #[sqlx(skip)]
    pub via_user: bool,
}

pub const COMMAND_COLS: &str =
    "id, application_id, server_id, type, name, description, options, default_member_permissions, dm_permission, nsfw, version, integration_types, contexts";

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
            "contexts": bits_to_list(self.contexts),
            "integration_types": bits_to_list(self.integration_types),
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
                // People who added the app to their account.
                let users: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM user_app_installs WHERE application_id = ?")
                    .bind(app_id)
                    .fetch_all(&state.db)
                    .await
                    .unwrap_or_default();
                for chunk in users.chunks(500) {
                    state.gateway.dispatch(Target::Users(chunk.iter().map(|u| u.0).collect()), "APPLICATION_COMMAND_PERMISSIONS_UPDATE", data.clone());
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
                "UPDATE application_commands SET description = ?, options = ?, default_member_permissions = ?, dm_permission = ?, nsfw = ?, version = ?, \
                 integration_types = ?, contexts = ? WHERE id = ?",
            )
            .bind(&c.description)
            .bind(&c.options)
            .bind(c.default_member_permissions)
            .bind(c.dm_permission)
            .bind(c.nsfw)
            .bind(version)
            .bind(c.integration_types)
            .bind(c.contexts)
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
                "INSERT INTO application_commands (id, application_id, server_id, type, name, description, options, default_member_permissions, dm_permission, nsfw, version, \
                 integration_types, contexts) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
            .bind(c.integration_types)
            .bind(c.contexts)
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
    integration_types: Option<Vec<u8>>,
    contexts: Option<Vec<u8>>,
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
        integration_types: Some(body.integration_types.unwrap_or_else(|| bits_to_list(old.integration_types))),
        // Turning dm_permission off narrows the contexts to servers.
        contexts: Some(match (body.contexts, body.dm_permission) {
            (Some(c), _) => c,
            (None, Some(false)) => vec![0],
            (None, Some(true)) => vec![0, 1, 2],
            (None, None) => bits_to_list(old.contexts),
        }),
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
        "UPDATE application_commands SET name = ?, description = ?, options = ?, default_member_permissions = ?, dm_permission = ?, nsfw = ?, version = ?, \
         integration_types = ?, contexts = ? WHERE id = ?",
    )
    .bind(&c.name)
    .bind(&c.description)
    .bind(&c.options)
    .bind(c.default_member_permissions)
    .bind(c.dm_permission)
    .bind(c.nsfw)
    .bind(state.id())
    .bind(c.integration_types)
    .bind(c.contexts)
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

/// Commands this person can use in this channel: from apps added to the server (or bots in the
/// DM), and from apps they added to their own account.
pub async fn commands_for(state: &AppState, ch: &models::Channel, p: u64, user_id: u64) -> ApiResult<Vec<CommandRow>> {
    let server_apps = apps_in_channel(state, ch).await?;
    let user_apps: Vec<(u64,)> = sqlx::query_as("SELECT application_id FROM user_app_installs WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(&state.db)
        .await?;
    let user_apps: Vec<u64> = user_apps.into_iter().map(|r| r.0).collect();
    let mut apps: Vec<u64> = server_apps.iter().chain(user_apps.iter()).copied().collect();
    apps.sort_unstable();
    apps.dedup();
    let mut out = Vec::new();
    for app in apps {
        // In a DM, is this app's bot one of the people in it?
        let bot_dm = ch.server_id.is_none() && server_apps.contains(&app);
        let ctx = match ch.server_id {
            Some(_) => CTX_SERVER,
            None if bot_dm => CTX_BOT_DM,
            None => CTX_PRIVATE,
        };
        let rows: Vec<CommandRow> = sqlx::query_as(&format!(
            "SELECT {COMMAND_COLS} FROM application_commands WHERE application_id = ? AND (server_id = 0 OR server_id = ?) ORDER BY type, name"
        ))
        .bind(app)
        .bind(ch.server_id.unwrap_or(u64::MAX))
        .fetch_all(&state.db)
        .await?;
        for mut r in rows {
            let by_server = server_apps.contains(&app)
                && r.integration_types & INSTALL_SERVER != 0
                && r.contexts & ctx != 0
                && (ch.server_id.is_none() || r.allowed(p));
            let by_user = !by_server
                && r.server_id == 0
                && user_apps.contains(&app)
                && r.integration_types & INSTALL_USER != 0
                && r.contexts & ctx != 0;
            if by_server || by_user {
                r.via_user = by_user;
                out.push(r);
            }
        }
    }
    Ok(out)
}

/// GET /channels/{id}/application-commands: what the "/" menu and the Apps menus offer here.
pub async fn channel_commands(State(state): State<AppState>, user: AuthUser, Path(channel_id): Path<String>) -> ApiResult<Json<Value>> {
    let (ch, p) = super::channels::visible_channel(&state, id(&channel_id)?, user.id).await?;
    let cmds = commands_for(&state, &ch, p, user.id).await?;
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
    /// 0 (default): add to a server. 1: add to your own account.
    integration_type: Option<u8>,
    /// "code" for sign-in with a redirect back to the app.
    response_type: Option<String>,
    redirect_uri: Option<String>,
}

/// Scopes this flow understands.
fn parse_scopes(s: &str) -> ApiResult<Vec<&str>> {
    let scopes: Vec<&str> = s.split([' ', '+', ',']).filter(|x| !x.is_empty()).collect();
    if scopes.is_empty() {
        return Ok(vec!["bot", "applications.commands"]);
    }
    for sc in &scopes {
        if !matches!(*sc, "bot" | "applications.commands" | "identify" | "email" | "guilds") {
            return Err(ApiError::bad(format!("The \"{sc}\" scope isn't supported here.")));
        }
    }
    Ok(scopes)
}

/// What a request asks for, checked against what the app allows.
struct Ask<'a> {
    scopes: Vec<&'a str>,
    /// Add to your own account (integration type 1).
    user_install: bool,
    /// Needs a server picked (bot, or server commands).
    server: bool,
    /// Sign-in with a code sent back to redirect_uri.
    code: bool,
}

fn check_ask<'a>(app: &AppRow, user: &AuthUser, scope: &'a str, integration_type: Option<u8>, response_type: Option<&str>, redirect: Option<&str>) -> ApiResult<Ask<'a>> {
    let scopes = parse_scopes(scope)?;
    let user_install = integration_type == Some(1);
    let code = response_type == Some("code");
    if response_type.is_some_and(|r| r != "code") {
        return Err(ApiError::bad("Only response_type=code is supported."));
    }
    if code && redirect.is_none() {
        return Err(ApiError::bad("Sign-in needs a redirect_uri."));
    }
    if !code && scopes.iter().any(|s| matches!(*s, "identify" | "email" | "guilds")) {
        return Err(ApiError::bad("The identify, email and guilds scopes need response_type=code and a redirect_uri."));
    }
    if user_install {
        if app.integration_types & INSTALL_USER == 0 {
            return Err(ApiError::bad("This app can't be added to accounts."));
        }
        if scopes.contains(&"bot") {
            return Err(ApiError::bad("The bot scope is for servers. Leave it out when adding the app to your account."));
        }
    }
    let server = !user_install && (scopes.contains(&"bot") || scopes.contains(&"applications.commands"));
    if server {
        if app.integration_types & INSTALL_SERVER == 0 {
            return Err(ApiError::bad("This app can only be added to accounts."));
        }
        if !app.bot_public && app.owner_id != user.id {
            return Err(ApiError::forbidden("Only this app's owner can add it right now."));
        }
    }
    Ok(Ask { scopes, user_install, server, code })
}

/// GET /oauth2/authorize: what the "Add app" page needs: the app, the permissions it asks for, and
/// the servers you can add it to.
pub async fn authorize_info(State(state): State<AppState>, user: AuthUser, Query(q): Query<AuthorizeQuery>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let app = load_app(&state, id(&q.client_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    let ask = check_ask(&app, &user, &q.scope, q.integration_type, q.response_type.as_deref(), q.redirect_uri.as_deref())?;
    if let Some(r) = &q.redirect_uri {
        super::oauth::check_redirect(&app, r)?;
    }
    let asked = match q.permissions.as_deref() {
        Some(p) => p.parse::<u64>().map_err(|_| ApiError::bad("Bad permissions."))? & perms::ALL,
        None => app.default_permissions,
    };
    let mut servers = Vec::new();
    if ask.server {
        let rows: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;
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
    }
    let installed_for_me: Option<(u64,)> = sqlx::query_as("SELECT application_id FROM user_app_installs WHERE application_id = ? AND user_id = ?")
        .bind(app.id)
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    let mut a = app.public_json();
    a["bot"] = serde_json::to_value(models::load_user(&state.db, app.id).await?).unwrap();
    Ok(Json(json!({
        "application": a,
        "scopes": ask.scopes,
        "permissions": asked.to_string(),
        "servers": servers,
        "integration_type": if ask.user_install { 1 } else { 0 },
        "needs_server": ask.server,
        "sign_in": ask.code,
        "redirect_uri": q.redirect_uri,
        "installed_for_me": installed_for_me.is_some(),
    })))
}

#[derive(Deserialize)]
pub struct AuthorizeBody {
    client_id: String,
    #[serde(default)]
    scope: String,
    permissions: Option<Value>,
    #[serde(alias = "guild_id")]
    server_id: Option<String>,
    integration_type: Option<u8>,
    response_type: Option<String>,
    redirect_uri: Option<String>,
    state: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
}

/// POST /oauth2/authorize: add the app to a server (with its bot and a role holding the
/// permissions) or to your account, and/or sign in to it (returns `location` to send you back).
pub async fn authorize(State(state): State<AppState>, user: AuthUser, Json(body): Json<AuthorizeBody>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let app = load_app(&state, id(&body.client_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    let ask = check_ask(&app, &user, &body.scope, body.integration_type, body.response_type.as_deref(), body.redirect_uri.as_deref())?;
    if body.code_challenge.is_some() && body.code_challenge_method.as_deref().unwrap_or("S256") != "S256" {
        return Err(ApiError::bad("Only the S256 code_challenge_method is supported."));
    }
    if let Some(r) = &body.redirect_uri {
        super::oauth::check_redirect(&app, r)?;
    }
    let mut out = json!({ "ok": true });
    if ask.server {
        let sid = id(body.server_id.as_deref().ok_or_else(|| ApiError::bad("Pick a server."))?)?;
        out = add_to_server(&state, &user, &app, &ask.scopes, body.permissions.as_ref(), sid).await?;
    }
    if ask.user_install {
        sqlx::query("INSERT INTO user_app_installs (application_id, user_id, scopes) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE scopes = VALUES(scopes)")
            .bind(app.id)
            .bind(user.id)
            .bind(ask.scopes.join(" "))
            .execute(&state.db)
            .await?;
        state.gateway.dispatch(
            Target::Users(vec![user.id]),
            "APPLICATION_COMMAND_PERMISSIONS_UPDATE",
            json!({ "application_id": app.id.to_string() }),
        );
        out["installed_for_me"] = json!(true);
    }
    if ask.code {
        let redirect = body.redirect_uri.as_deref().unwrap_or_default();
        let location = super::oauth::issue_code(&state, &app, user.id, redirect, &ask.scopes, body.state.as_deref(), body.code_challenge.as_deref()).await?;
        out["location"] = json!(location);
    }
    Ok(Json(out))
}

async fn add_to_server(state: &AppState, user: &AuthUser, app: &AppRow, scopes: &[&str], permissions: Option<&Value>, sid: u64) -> ApiResult<Value> {
    let state = state.clone();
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
    let asked = match permissions {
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
    Ok(json!({ "ok": true, "server_id": sid.to_string(), "bot_added": bot_added, "permissions": granted.to_string() }))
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
            integration_types: INSTALL_SERVER, contexts: CTX_SERVER, via_user: false,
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

    #[test]
    fn install_and_context_bits() {
        assert_eq!(list_to_bits(&[0, 1], 1), 3);
        assert_eq!(list_to_bits(&[2, 9], 2), 4);
        assert_eq!(bits_to_list(5), vec![0, 2]);
        let input = |v: Value| clean_command(serde_json::from_value::<CommandInput>(v).unwrap()).unwrap();
        let c = input(json!({ "name": "a", "description": "a", "dm_permission": false }));
        assert_eq!((c.integration_types, c.contexts, c.dm_permission), (INSTALL_SERVER, CTX_SERVER, false));
        let c = input(json!({ "name": "a", "description": "a", "integration_types": [1], "contexts": [2] }));
        assert_eq!((c.integration_types, c.contexts, c.dm_permission), (INSTALL_USER, CTX_PRIVATE, true));
    }
}
