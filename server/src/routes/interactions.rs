//! Interactions: someone runs a slash command, clicks a button, picks from a menu, or submits a form,
//! and the app answers. Same flow and JSON as Discord's interactions:
//!
//! 1. The client sends `POST /interactions`.
//! 2. Phoenix sends the app an interaction: `INTERACTION_CREATE` on the gateway, or a signed HTTP
//!    POST to the app's interactions endpoint (Ed25519, `X-Signature-Ed25519` + `X-Signature-Timestamp`).
//! 3. The app answers within 3 seconds with `POST /interactions/{id}/{token}/callback` (or in the HTTP
//!    reply). It can then follow up for 15 minutes through `/webhooks/{application_id}/{token}`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use ed25519_dalek::Signer;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

use super::apps::{self, option_type, AppRow, CommandOption, CommandRow};
use super::channels::{target_for, visible_channel};
use super::components;
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::perms;
use crate::state::AppState;

pub mod kind {
    pub const PING: u8 = 1;
    pub const APPLICATION_COMMAND: u8 = 2;
    pub const MESSAGE_COMPONENT: u8 = 3;
    pub const AUTOCOMPLETE: u8 = 4;
    pub const MODAL_SUBMIT: u8 = 5;
}

pub mod callback {
    pub const PONG: u8 = 1;
    pub const CHANNEL_MESSAGE: u8 = 4;
    pub const DEFERRED_CHANNEL_MESSAGE: u8 = 5;
    pub const DEFERRED_UPDATE_MESSAGE: u8 = 6;
    pub const UPDATE_MESSAGE: u8 = 7;
    pub const AUTOCOMPLETE_RESULT: u8 = 8;
    pub const MODAL: u8 = 9;
}

/// Message flags.
pub const EPHEMERAL: u32 = 1 << 6;
pub const LOADING: u32 = 1 << 7;
const SUPPRESS_EMBEDS: u32 = 1 << 2;

const STATE_WAITING: u8 = 0;
const STATE_ANSWERED: u8 = 1;
const STATE_DEFERRED: u8 = 2;
const STATE_FAILED: u8 = 3;

/// How long the app has to answer, and how long its token works afterwards.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
const TOKEN_MINUTES: i64 = 15;

#[derive(sqlx::FromRow, Clone)]
pub struct IxRow {
    pub id: u64,
    pub application_id: u64,
    #[sqlx(rename = "type")]
    pub kind: u8,
    pub token: String,
    pub user_id: u64,
    pub channel_id: u64,
    pub server_id: Option<u64>,
    pub message_id: Option<u64>,
    pub name: Option<String>,
    pub state: u8,
    pub original_id: Option<u64>,
    pub nonce: Option<String>,
    /// Came through an app the person added to their account.
    pub via_user: bool,
}

const IX_COLS: &str =
    "id, application_id, type, token, user_id, channel_id, server_id, message_id, name, state, original_id, nonce, via_user";

fn new_token(ix_id: u64) -> String {
    use base64::Engine;
    use rand::RngCore;
    let mut b = [0u8; 48];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("aW50ZXJhY3Rpb24:{ix_id}:{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn load_ix(state: &AppState, ix_id: u64) -> ApiResult<Option<IxRow>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {IX_COLS} FROM interactions WHERE id = ? AND created_at > CURRENT_TIMESTAMP(3) - INTERVAL {TOKEN_MINUTES} MINUTE"
    ))
    .bind(ix_id)
    .fetch_optional(&state.db)
    .await?)
}

/// An interaction by its token, for the app that owns it.
async fn by_app_token(state: &AppState, app_id: u64, token: &str) -> ApiResult<IxRow> {
    // Tokens carry the interaction id so lookup is by primary key, then compared in constant time.
    let ix_id = token.split(':').nth(1).and_then(|s| s.parse::<u64>().ok()).ok_or(ApiError::NotFound("Interaction"))?;
    let ix = load_ix(state, ix_id).await?.ok_or(ApiError::NotFound("Interaction"))?;
    if ix.application_id != app_id || !same(&ix.token, token) {
        return Err(ApiError::NotFound("Interaction"));
    }
    Ok(ix)
}

// ---------------------------------------------------------------------------------------------
// Sending interactions to apps

/// Sign a body the way Discord does: Ed25519 over timestamp + body.
pub fn sign(app: &AppRow, timestamp: &str, body: &[u8]) -> Option<String> {
    let key = app.signing_key()?;
    let mut msg = timestamp.as_bytes().to_vec();
    msg.extend_from_slice(body);
    Some(hex::encode(key.sign(&msg).to_bytes()))
}

async fn post_to_endpoint(state: &AppState, app: &AppRow, url: &str, payload: &Value) -> anyhow::Result<Value> {
    let body = serde_json::to_vec(payload)?;
    let ts = chrono::Utc::now().timestamp().to_string();
    let sig = sign(app, &ts, &body).ok_or_else(|| anyhow::anyhow!("app has no signing key"))?;
    let reply = crate::outbound::post_json(
        url,
        body,
        &[("x-signature-ed25519", sig), ("x-signature-timestamp", ts)],
        state.cfg.developers.allow_private_endpoints,
        ANSWER_WITHIN,
    )
    .await?;
    if !(200..300).contains(&reply.status) {
        anyhow::bail!("the endpoint answered {}", reply.status);
    }
    if reply.body.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&reply.body)?)
}

/// Before saving an interactions endpoint, check it answers a signed PING with a PONG, and that it
/// refuses a request with a bad signature (so it really checks them).
pub async fn verify_endpoint(state: &AppState, app: &AppRow, url: &str) -> ApiResult<()> {
    let ping = json!({ "id": state.id().to_string(), "application_id": app.id.to_string(), "type": kind::PING, "token": "ping", "version": 1 });
    match post_to_endpoint(state, app, url, &ping).await {
        Ok(v) if v["type"].as_u64() == Some(callback::PONG as u64) => {}
        Ok(_) => return Err(ApiError::bad("The interactions endpoint must answer a PING with {\"type\": 1}.")),
        Err(e) => return Err(ApiError::bad(format!("Couldn't reach the interactions endpoint: {e}"))),
    }
    let body = serde_json::to_vec(&ping).unwrap();
    let ts = chrono::Utc::now().timestamp().to_string();
    let bad_sig = hex::encode([0u8; 64]);
    let reply = crate::outbound::post_json(
        url,
        body,
        &[("x-signature-ed25519", bad_sig), ("x-signature-timestamp", ts)],
        state.cfg.developers.allow_private_endpoints,
        ANSWER_WITHIN,
    )
    .await;
    if matches!(reply, Ok(ref r) if (200..300).contains(&r.status)) {
        return Err(ApiError::bad("The interactions endpoint accepted a request with a bad signature. Check X-Signature-Ed25519 against your app's public key."));
    }
    Ok(())
}

fn fail(state: &AppState, ix: &IxRow, message: &str) {
    state.gateway.dispatch(
        Target::Users(vec![ix.user_id]),
        "INTERACTION_FAILURE",
        json!({ "id": ix.id.to_string(), "nonce": ix.nonce, "message": message }),
    );
}

/// Hand the interaction to the app and start the 3-second clock.
async fn deliver(state: &AppState, app: &AppRow, ix: &IxRow, payload: Value) -> ApiResult<()> {
    if let Some(url) = app.interactions_url.clone() {
        let (state2, app_id, ix2) = (state.clone(), app.id, ix.clone());
        tokio::spawn(async move {
            let Ok(Some(app)) = apps::load_app(&state2, app_id).await else { return };
            match post_to_endpoint(&state2, &app, &url, &payload).await {
                Ok(Value::Null) => {} // It may answer through the callback route instead.
                Ok(resp) => {
                    if let Err(e) = respond(&state2, &ix2, resp).await {
                        tracing::info!("interaction {} reply rejected: {e}", ix2.id);
                        if claim(&state2, ix2.id, STATE_FAILED).await.unwrap_or(false) {
                            fail(&state2, &ix2, &format!("The app's reply was invalid: {e}"));
                        }
                    }
                }
                Err(e) => {
                    tracing::info!("interactions endpoint for app {app_id} failed: {e}");
                    if claim(&state2, ix2.id, STATE_FAILED).await.unwrap_or(false) {
                        fail(&state2, &ix2, "The app didn't respond.");
                    }
                }
            }
        });
    } else {
        state.gateway.dispatch(Target::Users(vec![app.id]), "INTERACTION_CREATE", &payload);
    }
    let (state2, ix2) = (state.clone(), ix.clone());
    tokio::spawn(async move {
        tokio::time::sleep(ANSWER_WITHIN + Duration::from_millis(500)).await;
        if claim(&state2, ix2.id, STATE_FAILED).await.unwrap_or(false) {
            fail(&state2, &ix2, "The app didn't respond in time.");
        }
    });
    Ok(())
}

/// Move an interaction out of "waiting". Only the first caller wins.
async fn claim(state: &AppState, ix_id: u64, to: u8) -> ApiResult<bool> {
    Ok(sqlx::query("UPDATE interactions SET state = ? WHERE id = ? AND state = ?")
        .bind(to)
        .bind(ix_id)
        .bind(STATE_WAITING)
        .execute(&state.db)
        .await?
        .rows_affected()
        == 1)
}

// ---------------------------------------------------------------------------------------------
// Creating interactions (from the client)

#[derive(Deserialize)]
pub struct NewInteraction {
    #[serde(rename = "type")]
    kind: u8,
    application_id: Option<String>,
    channel_id: String,
    message_id: Option<String>,
    #[serde(default)]
    data: Value,
    nonce: Option<String>,
}

/// The options someone filled in, checked against the command's definition, plus the users,
/// members, roles, and channels they point at (Discord's `resolved`).
struct Resolved {
    users: serde_json::Map<String, Value>,
    members: serde_json::Map<String, Value>,
    roles: serde_json::Map<String, Value>,
    channels: serde_json::Map<String, Value>,
    messages: serde_json::Map<String, Value>,
}

impl Resolved {
    fn new() -> Self {
        Self {
            users: Default::default(),
            members: Default::default(),
            roles: Default::default(),
            channels: Default::default(),
            messages: Default::default(),
        }
    }

    fn to_json(&self) -> Option<Value> {
        let mut v = serde_json::Map::new();
        for (k, m) in [("users", &self.users), ("members", &self.members), ("roles", &self.roles), ("channels", &self.channels), ("messages", &self.messages)] {
            if !m.is_empty() {
                v.insert(k.into(), Value::Object(m.clone()));
            }
        }
        (!v.is_empty()).then_some(Value::Object(v))
    }

    async fn user(&mut self, state: &AppState, server_id: Option<u64>, uid: u64) -> ApiResult<bool> {
        let Some(u) = models::load_user(&state.db, uid).await? else { return Ok(false) };
        self.users.insert(uid.to_string(), serde_json::to_value(&u).unwrap());
        if let Some(sid) = server_id {
            if let Some(m) = models::load_member(&state.db, sid, uid).await? {
                let mut mv = serde_json::to_value(&m).unwrap();
                if let Some(o) = mv.as_object_mut() {
                    o.remove("user");
                    o.insert("nick".into(), json!(m.nickname));
                }
                self.members.insert(uid.to_string(), mv);
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn role(&mut self, state: &AppState, server_id: Option<u64>, rid: u64) -> ApiResult<bool> {
        let Some(sid) = server_id else { return Ok(false) };
        let r: Option<models::Role> = sqlx::query_as(&format!("SELECT {} FROM roles WHERE id = ? AND server_id = ?", models::ROLE_COLS))
            .bind(rid)
            .bind(sid)
            .fetch_optional(&state.db)
            .await?;
        match r {
            Some(r) => {
                self.roles.insert(rid.to_string(), serde_json::to_value(r).unwrap());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn channel(&mut self, state: &AppState, user: u64, server_id: Option<u64>, cid: u64) -> ApiResult<bool> {
        let Ok((ch, p)) = visible_channel(state, cid, user).await else { return Ok(false) };
        if ch.server_id != server_id || server_id.is_none() {
            return Ok(false);
        }
        self.channels.insert(
            cid.to_string(),
            json!({ "id": cid.to_string(), "name": ch.name, "type": ch.kind, "parent_id": ch.parent_id.map(|p| p.to_string()), "permissions": p.to_string() }),
        );
        Ok(true)
    }
}

fn find_opt<'a>(defs: &'a [CommandOption], name: &str) -> ApiResult<&'a CommandOption> {
    defs.iter().find(|d| d.name == name).ok_or_else(|| ApiError::bad(format!("Unknown option \"{name}\".")))
}

/// Check the filled-in options against the definition. Returns the cleaned options and the
/// subcommand path ("group sub") for "used /cmd group sub".
fn check_values(
    defs: &[CommandOption],
    given: &[Value],
    autocomplete: bool,
    path: &mut Vec<String>,
    refs: &mut Vec<(u8, u64)>,
    focused: &mut bool,
) -> ApiResult<Vec<Value>> {
    let mut out = Vec::new();
    if defs.first().is_some_and(|d| d.kind <= option_type::SUB_COMMAND_GROUP) {
        // Exactly one subcommand (or group) must be picked.
        let [pick] = given else { return Err(ApiError::bad("Pick a subcommand.")) };
        let name = pick["name"].as_str().unwrap_or_default();
        let def = find_opt(defs, name)?;
        path.push(def.name.clone());
        let inner: Vec<Value> = pick["options"].as_array().cloned().unwrap_or_default();
        let inner = check_values(&def.options, &inner, autocomplete, path, refs, focused)?;
        out.push(json!({ "type": def.kind, "name": def.name, "options": inner }));
        return Ok(out);
    }
    for d in defs.iter().filter(|d| d.required) {
        if !given.iter().any(|g| g["name"].as_str() == Some(d.name.as_str())) && !autocomplete {
            return Err(ApiError::bad(format!("Fill in \"{}\".", d.name)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for g in given {
        let name = g["name"].as_str().unwrap_or_default();
        let def = find_opt(defs, name)?;
        if !seen.insert(name) {
            return Err(ApiError::bad(format!("\"{name}\" was given twice.")));
        }
        let is_focused = g["focused"].as_bool() == Some(true);
        if is_focused {
            if !def.autocomplete || *focused {
                return Err(ApiError::bad("Bad autocomplete request."));
            }
            *focused = true;
        }
        let v = &g["value"];
        // While typing (autocomplete), the focused value is partial text.
        let value = if is_focused {
            json!(v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()).chars().take(100).collect::<String>())
        } else {
            match def.kind {
                option_type::STRING => {
                    let s = v.as_str().ok_or_else(|| ApiError::bad(format!("\"{name}\" must be text.")))?;
                    let n = s.chars().count();
                    if n > 6000 || def.min_length.is_some_and(|m| n < m as usize) || def.max_length.is_some_and(|m| n > m as usize) {
                        return Err(ApiError::bad(format!("\"{name}\" is the wrong length.")));
                    }
                    json!(s)
                }
                option_type::INTEGER | option_type::NUMBER => {
                    let n = v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).ok_or_else(|| ApiError::bad(format!("\"{name}\" must be a number.")))?;
                    if def.kind == option_type::INTEGER && n.fract() != 0.0 {
                        return Err(ApiError::bad(format!("\"{name}\" must be a whole number.")));
                    }
                    if def.min_value.is_some_and(|m| n < m) || def.max_value.is_some_and(|m| n > m) {
                        return Err(ApiError::bad(format!("\"{name}\" is out of range.")));
                    }
                    if def.kind == option_type::INTEGER { json!(n as i64) } else { json!(n) }
                }
                option_type::BOOLEAN => json!(v.as_bool().or_else(|| v.as_str().map(|s| s == "true")).ok_or_else(|| ApiError::bad(format!("\"{name}\" must be true or false.")))?),
                option_type::USER | option_type::CHANNEL | option_type::ROLE | option_type::MENTIONABLE => {
                    let s = v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string());
                    let rid = crate::ids::parse(s.trim_matches(|c: char| !c.is_ascii_digit())).ok_or_else(|| ApiError::bad(format!("\"{name}\" must be picked from the list.")))?;
                    refs.push((def.kind, rid));
                    json!(rid.to_string())
                }
                _ => return Err(ApiError::bad(format!("\"{name}\" isn't supported in this app yet."))),
            }
        };
        if !def.choices.is_empty() && !is_focused && !def.choices.iter().any(|c| c.value == value || c.value.as_f64().is_some_and(|f| Some(f) == value.as_f64())) {
            return Err(ApiError::bad(format!("Pick one of the choices for \"{name}\".")));
        }
        let mut o = json!({ "type": def.kind, "name": def.name, "value": value });
        if is_focused {
            o["focused"] = json!(true);
        }
        out.push(o);
    }
    Ok(out)
}

/// The interacting member (or user, in DMs) as the app sees it.
async fn who(state: &AppState, server_id: Option<u64>, user_id: u64, p: u64) -> ApiResult<(String, Value)> {
    match server_id {
        Some(sid) => {
            let m = models::load_member(&state.db, sid, user_id).await?.ok_or(ApiError::NotFound("Member"))?;
            let mut v = serde_json::to_value(&m).unwrap();
            v["nick"] = json!(m.nickname);
            v["permissions"] = json!(p.to_string());
            Ok(("member".into(), v))
        }
        None => Ok(("user".into(), serde_json::to_value(models::load_user(&state.db, user_id).await?).unwrap())),
    }
}

/// A message as the app sees it: it always sees the content of messages it's acting on.
async fn message_for_app(state: &AppState, ch: &models::Channel, mid: u64, viewer: u64) -> ApiResult<Option<Value>> {
    if let Some(mut m) = models::load_message(state, ch.id, mid, viewer).await? {
        m.server_id = ch.server_id.map(|s| s.to_string());
        let mut v = serde_json::to_value(&m).unwrap();
        v["author"] = serde_json::to_value(&m.author).unwrap();
        if ch.server_id.is_some() {
            v["guild_id"] = json!(ch.server_id.map(|s| s.to_string()));
        }
        return Ok(Some(v));
    }
    let eph: Option<(String,)> = sqlx::query_as("SELECT body FROM ephemeral_messages WHERE id = ? AND user_id = ?")
        .bind(mid)
        .bind(viewer)
        .fetch_optional(&state.db)
        .await?;
    Ok(eph.and_then(|(b,)| serde_json::from_str(&b).ok()))
}

/// POST /interactions: run a command, click a component, or submit a modal.
pub async fn create(State(state): State<AppState>, user: AuthUser, Json(body): Json<NewInteraction>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let (ch, p) = visible_channel(&state, id(&body.channel_id)?, user.id).await?;
    if let Some(sid) = ch.server_id {
        crate::routes::moderation::check_can_talk(&state, sid, user.id).await?;
    }
    let nonce = body.nonce.clone().map(|n| n.chars().take(64).collect::<String>());
    let mut message_id = None;
    let mut via_user = false;
    let (app_id, data, name) = match body.kind {
        kind::APPLICATION_COMMAND | kind::AUTOCOMPLETE => {
            if p & perms::SEND_MESSAGES == 0 && ch.server_id.is_some() {
                return Err(ApiError::forbidden("You can't use commands in this channel."));
            }
            let cmd_id = body.data["id"].as_str().map(id).transpose()?.ok_or_else(|| ApiError::bad("Which command?"))?;
            let available = apps::commands_for(&state, &ch, p, user.id).await?;
            let cmd: CommandRow = available.into_iter().find(|c| c.id == cmd_id).ok_or(ApiError::NotFound("Command"))?;
            via_user = cmd.via_user;
            let mut path = vec![cmd.name.clone()];
            let mut refs = Vec::new();
            let mut focused = false;
            let mut resolved = Resolved::new();
            let mut data = json!({ "id": cmd.id.to_string(), "name": cmd.name, "type": cmd.kind });
            if let Some(sid) = ch.server_id {
                data["guild_id"] = json!(sid.to_string());
            }
            if cmd.kind == 1 {
                let given: Vec<Value> = body.data["options"].as_array().cloned().unwrap_or_default();
                let defs = cmd.parsed_options();
                let opts = check_values(&defs, &given, body.kind == kind::AUTOCOMPLETE, &mut path, &mut refs, &mut focused)?;
                if body.kind == kind::AUTOCOMPLETE && !focused {
                    return Err(ApiError::bad("Bad autocomplete request."));
                }
                if !opts.is_empty() {
                    data["options"] = json!(opts);
                }
            } else {
                if body.kind == kind::AUTOCOMPLETE {
                    return Err(ApiError::bad("Bad autocomplete request."));
                }
                let target = body.data["target_id"].as_str().map(id).transpose()?.ok_or_else(|| ApiError::bad("Pick a target."))?;
                data["target_id"] = json!(target.to_string());
                if cmd.kind == 2 {
                    refs.push((option_type::USER, target));
                } else {
                    let m = message_for_app(&state, &ch, target, user.id).await?.ok_or(ApiError::NotFound("Message"))?;
                    resolved.messages.insert(target.to_string(), m);
                }
            }
            for (k, rid) in refs {
                let ok = match k {
                    option_type::USER => resolved.user(&state, ch.server_id, rid).await?,
                    option_type::ROLE => resolved.role(&state, ch.server_id, rid).await?,
                    option_type::CHANNEL => resolved.channel(&state, user.id, ch.server_id, rid).await?,
                    _ => resolved.user(&state, ch.server_id, rid).await? || resolved.role(&state, ch.server_id, rid).await?,
                };
                if !ok {
                    return Err(ApiError::bad("One of the options points at something that isn't here."));
                }
            }
            if let Some(r) = resolved.to_json() {
                data["resolved"] = r;
            }
            // Slash commands are remembered as "/name sub" so replies can say "used /name sub".
            let label = if cmd.kind == 1 { format!("/{}", path.join(" ")) } else { cmd.name.clone() };
            (cmd.application_id, data, label)
        }
        kind::MESSAGE_COMPONENT => {
            let mid = body.message_id.as_deref().map(id).transpose()?.ok_or_else(|| ApiError::bad("Which message?"))?;
            let msg = message_for_app(&state, &ch, mid, user.id).await?.ok_or(ApiError::NotFound("Message"))?;
            let app_id = msg["application_id"].as_str().and_then(crate::ids::parse).ok_or_else(|| ApiError::bad("That message has no app."))?;
            let custom_id = body.data["custom_id"].as_str().unwrap_or_default();
            let comp = components::find(&msg["components"], custom_id).ok_or_else(|| ApiError::bad("That button or menu is gone."))?;
            if comp["disabled"].as_bool() == Some(true) {
                return Err(ApiError::bad("That's turned off."));
            }
            let ctype = comp["type"].as_u64().unwrap_or(0);
            let mut data = json!({ "custom_id": custom_id, "component_type": ctype });
            if ctype != components::BUTTON {
                let values: Vec<String> = body.data["values"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default();
                let min = comp["min_values"].as_u64().unwrap_or(1) as usize;
                let max = comp["max_values"].as_u64().unwrap_or(1) as usize;
                if values.len() < min || values.len() > max {
                    return Err(ApiError::bad(format!("Pick {min} to {max}.")));
                }
                let mut resolved = Resolved::new();
                for v in &values {
                    let ok = match ctype {
                        components::STRING_SELECT => comp["options"].as_array().is_some_and(|o| o.iter().any(|o| o["value"].as_str() == Some(v.as_str()))),
                        _ => {
                            let rid = crate::ids::parse(v).ok_or_else(|| ApiError::bad("Bad pick."))?;
                            match ctype {
                                components::USER_SELECT => resolved.user(&state, ch.server_id, rid).await?,
                                components::ROLE_SELECT => resolved.role(&state, ch.server_id, rid).await?,
                                components::CHANNEL_SELECT => resolved.channel(&state, user.id, ch.server_id, rid).await?,
                                _ => resolved.user(&state, ch.server_id, rid).await? || resolved.role(&state, ch.server_id, rid).await?,
                            }
                        }
                    };
                    if !ok {
                        return Err(ApiError::bad("That isn't one of the choices."));
                    }
                }
                data["values"] = json!(values);
                if let Some(r) = resolved.to_json() {
                    data["resolved"] = r;
                }
            }
            message_id = Some(mid);
            (app_id, data, String::new())
        }
        kind::MODAL_SUBMIT => {
            let app_id = body.application_id.as_deref().map(id).transpose()?.ok_or_else(|| ApiError::bad("Which app?"))?;
            // The modal must have been opened by an interaction of this user with this app, here, recently.
            let custom_id = body.data["custom_id"].as_str().unwrap_or_default().chars().take(100).collect::<String>();
            let opened: Option<(u64, Option<u64>)> = sqlx::query_as(&format!(
                "SELECT id, message_id FROM interactions WHERE application_id = ? AND user_id = ? AND channel_id = ? AND state = {STATE_ANSWERED} \
                 AND type IN (2, 3) AND created_at > CURRENT_TIMESTAMP(3) - INTERVAL {TOKEN_MINUTES} MINUTE ORDER BY id DESC LIMIT 1"
            ))
            .bind(app_id)
            .bind(user.id)
            .bind(ch.id)
            .fetch_optional(&state.db)
            .await?;
            let Some((_, from_message)) = opened else {
                return Err(ApiError::bad("That form has expired. Run the command again."));
            };
            message_id = from_message;
            let mut rows = Vec::new();
            for row in body.data["components"].as_array().cloned().unwrap_or_default().into_iter().take(5) {
                let input = row["components"].get(0).cloned().or_else(|| row.get("component").cloned()).unwrap_or_default();
                let value: String = input["value"].as_str().unwrap_or_default().chars().take(4000).collect();
                let cid: String = input["custom_id"].as_str().unwrap_or_default().chars().take(100).collect();
                rows.push(json!({ "type": 1, "components": [{ "type": 4, "custom_id": cid, "value": value }] }));
            }
            (app_id, json!({ "custom_id": custom_id, "components": rows }), String::new())
        }
        _ => return Err(ApiError::bad("Unknown interaction type.")),
    };

    let app = apps::load_app(&state, app_id).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.interactions_url.is_none() && !state.gateway.is_connected(app.id) {
        return Err(ApiError::bad(format!("{} is offline right now. Try again later.", app.name)));
    }
    let ix_id = state.id();
    let token = new_token(ix_id);
    sqlx::query(
        "INSERT INTO interactions (id, application_id, type, token, user_id, channel_id, server_id, message_id, name, nonce, via_user) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(ix_id)
    .bind(app.id)
    .bind(body.kind)
    .bind(&token)
    .bind(user.id)
    .bind(ch.id)
    .bind(ch.server_id)
    .bind(message_id)
    .bind((!name.is_empty()).then_some(&name))
    .bind(&nonce)
    .bind(via_user)
    .execute(&state.db)
    .await?;
    let ix = load_ix(&state, ix_id).await?.ok_or(ApiError::NotFound("Interaction"))?;

    let (who_key, who_val) = who(&state, ch.server_id, user.id, p).await?;
    let app_perms = perms::channel_perms(&state.db, ch.id, app.id).await.unwrap_or(0);
    let mut channel = serde_json::to_value(&ch).unwrap();
    channel["permissions"] = json!(p.to_string());
    let mut payload = json!({
        "id": ix_id.to_string(),
        "application_id": app.id.to_string(),
        "type": body.kind,
        "data": data,
        "channel_id": ch.id.to_string(),
        "channel": channel,
        "token": token,
        "version": 1,
        "app_permissions": app_perms.to_string(),
        "locale": "en-US",
        "entitlements": [],
        "attachment_size_limit": state.cfg.storage.max_upload_mb * 1024 * 1024,
        "authorizing_integration_owners": owners(&ix),
        "context": match ch.server_id {
            Some(_) => 0,
            None if via_user && !ch_has_member(&state, ch.id, app.id).await => 2,
            None => 1,
        },
    });
    payload[who_key.as_str()] = who_val;
    if let Some(sid) = ch.server_id {
        payload["guild_id"] = json!(sid.to_string());
        payload["guild"] = json!({ "id": sid.to_string(), "locale": "en-US", "features": [] });
        payload["guild_locale"] = json!("en-US");
        let user_json = models::load_user(&state.db, user.id).await?;
        payload["member"]["user"] = serde_json::to_value(user_json).unwrap();
    }
    if let Some(mid) = message_id {
        if let Some(m) = message_for_app(&state, &ch, mid, user.id).await? {
            payload["message"] = m;
        }
    }
    deliver(&state, &app, &ix, payload).await?;
    Ok(Json(json!({ "id": ix_id.to_string(), "nonce": nonce })))
}

// ---------------------------------------------------------------------------------------------
// Answers from apps

/// Message fields an app can send (Discord's shape). Unknown fields (tts, attachments, poll, ...)
/// are ignored.
#[derive(Deserialize, Default)]
pub struct AppMessage {
    pub content: Option<String>,
    pub embeds: Option<Vec<super::webhooks::InEmbed>>,
    pub components: Option<Value>,
    #[serde(default)]
    pub flags: u32,
    pub allowed_mentions: Option<AllowedMentions>,
}

#[derive(Deserialize, Default, Clone)]
pub struct AllowedMentions {
    #[serde(default)]
    pub parse: Vec<String>,
    #[serde(default)]
    pub users: Vec<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    /// Accepted for Discord compatibility; Phoenix app replies don't reply to a message.
    #[serde(default = "yes")]
    #[allow(dead_code)]
    pub replied_user: bool,
}

fn yes() -> bool {
    true
}

impl AppMessage {
    pub fn from_value(v: &Value) -> ApiResult<Self> {
        if v.is_null() {
            return Ok(Self::default());
        }
        serde_json::from_value(v.clone()).map_err(|e| ApiError::bad(format!("Bad message: {e}")))
    }
}

/// Checked message parts ready to store.
pub struct CleanMessage {
    pub content: Option<String>,
    pub embeds: Option<Option<String>>,
    pub components: Option<Option<String>>,
    pub flags: u32,
    pub allowed_mentions: Option<AllowedMentions>,
}

pub fn clean_app_message(state: &AppState, m: AppMessage, require_body: bool) -> ApiResult<CleanMessage> {
    let content = m.content.map(|c| c.trim_end().to_owned());
    let max = state.cfg.limits.message_length.max(2000);
    if content.as_deref().is_some_and(|c| c.chars().count() > max) {
        return Err(ApiError::bad(format!("Messages can be up to {max} characters.")));
    }
    let embeds = match m.embeds {
        Some(list) => {
            if list.len() > 10 {
                return Err(ApiError::bad("Up to 10 embeds per message."));
            }
            let e: Vec<crate::embeds::Embed> = list.into_iter().map(super::webhooks::convert).collect();
            Some((!e.is_empty()).then(|| serde_json::to_string(&e).unwrap()))
        }
        None => None,
    };
    let components = match &m.components {
        Some(c) => Some(components::clean_message_components(c)?),
        None => None,
    };
    if require_body
        && content.as_deref().is_none_or(|c| c.trim().is_empty())
        && embeds.as_ref().is_none_or(Option::is_none)
        && components.as_ref().is_none_or(Option::is_none)
    {
        return Err(ApiError::bad("Cannot send an empty message."));
    }
    Ok(CleanMessage { content, embeds, components, flags: m.flags & (EPHEMERAL | SUPPRESS_EMBEDS), allowed_mentions: m.allowed_mentions })
}

/// Mentions an app message may ping: what the bot could mention, narrowed by allowed_mentions.
async fn app_mentions(state: &AppState, ch: &models::Channel, app_id: u64, content: &str, allowed: Option<&AllowedMentions>) -> ApiResult<models::Mentions> {
    let p = perms::channel_perms(&state.db, ch.id, app_id).await.unwrap_or(0);
    let mut m = super::reading::parse(state, ch, p, app_id, content, None).await?;
    if let Some(a) = allowed {
        let all_users = a.parse.iter().any(|x| x == "users");
        let all_roles = a.parse.iter().any(|x| x == "roles");
        m.users.retain(|u| all_users || a.users.iter().any(|x| x == &u.to_string()));
        m.roles.retain(|r| all_roles || a.roles.iter().any(|x| x == &r.to_string()));
        m.everyone &= a.parse.iter().any(|x| x == "everyone");
    }
    Ok(m)
}

async fn ephemeral_json(state: &AppState, ix: &IxRow, mid: u64, c: &CleanMessage, loading: bool) -> ApiResult<Value> {
    let author = models::load_user(&state.db, ix.application_id).await?;
    let embeds = crate::embeds::for_client(state, &c.embeds.clone().flatten());
    let mut flags = EPHEMERAL | (c.flags & SUPPRESS_EMBEDS);
    if loading {
        flags |= LOADING;
    }
    Ok(json!({
        "id": mid.to_string(),
        "channel_id": ix.channel_id.to_string(),
        "server_id": ix.server_id.map(|s| s.to_string()),
        "author": author,
        "content": c.content.clone().unwrap_or_default(),
        "type": message_type(ix),
        "reply_to_id": null,
        "edited_at": null,
        "created_at": chrono::Utc::now(),
        "reactions": [],
        "attachments": [],
        "embeds": embeds,
        "components": c.components.clone().flatten().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or_else(|| json!([])),
        "pinned": false,
        "mentions": [],
        "mention_roles": [],
        "mention_everyone": false,
        "flags": flags,
        "application_id": ix.application_id.to_string(),
        "interaction_metadata": interaction_meta(state, ix).await?,
    }))
}

/// 20 marks a reply to a command (Discord's number); everything else is a normal message.
fn message_type(ix: &IxRow) -> u8 {
    if ix.kind == kind::APPLICATION_COMMAND { 20 } else { 0 }
}

/// Who let the app answer here: the server ("0") or the person's own install ("1").
fn owners(ix: &IxRow) -> Value {
    match (ix.via_user, ix.server_id) {
        (false, Some(sid)) => json!({ "0": sid.to_string() }),
        _ => json!({ "1": ix.user_id.to_string() }),
    }
}

async fn ch_has_member(state: &AppState, channel_id: u64, user_id: u64) -> bool {
    sqlx::query_as::<_, (u64,)>("SELECT user_id FROM channel_recipients WHERE channel_id = ? AND user_id = ?")
        .bind(channel_id)
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .is_some()
}

/// Apps someone added to their own account answer only them in servers where they can't use
/// external apps (Discord's rule).
async fn forced_private(state: &AppState, ix: &IxRow) -> bool {
    if !ix.via_user || ix.server_id.is_none() {
        return false;
    }
    let p = perms::channel_perms(&state.db, ix.channel_id, ix.user_id).await.unwrap_or(0);
    p & perms::ADMINISTRATOR == 0 && p & perms::USE_EXTERNAL_APPS == 0
}

async fn interaction_meta(state: &AppState, ix: &IxRow) -> ApiResult<Value> {
    Ok(json!({
        "id": ix.id.to_string(),
        "type": ix.kind,
        "name": ix.name,
        "command_name": ix.name.as_deref().map(|n| n.trim_start_matches('/')),
        "user_id": ix.user_id.to_string(),
        "user": models::load_user(&state.db, ix.user_id).await?,
        "authorizing_integration_owners": owners(ix),
    }))
}

/// Post a message from the app in answer to an interaction. Returns its id.
async fn post_reply(state: &AppState, ix: &IxRow, mut c: CleanMessage, loading: bool) -> ApiResult<(u64, Value)> {
    if forced_private(state, ix).await {
        c.flags |= EPHEMERAL;
    }
    let ephemeral = c.flags & EPHEMERAL != 0;
    let mid = state.id();
    if ephemeral {
        let body = ephemeral_json(state, ix, mid, &c, loading).await?;
        sqlx::query("INSERT INTO ephemeral_messages (id, interaction_id, user_id, body) VALUES (?, ?, ?, ?)")
            .bind(mid)
            .bind(ix.id)
            .bind(ix.user_id)
            .bind(body.to_string())
            .execute(&state.db)
            .await?;
        state.gateway.dispatch(Target::Users(vec![ix.user_id]), "MESSAGE_CREATE", &body);
        return Ok((mid, body));
    }
    let ch = models::load_channel(&state.db, ix.channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
    let content = c.content.clone().unwrap_or_default();
    if !loading && !content.is_empty() {
        crate::automod::check(state, &ch, ix.application_id, &content).await?;
    }
    let mentions = app_mentions(state, &ch, ix.application_id, &content, c.allowed_mentions.as_ref()).await?;
    let mentions_json = (!super::reading::is_empty(&mentions)).then(|| serde_json::to_string(&mentions).unwrap());
    let meta = (ix.kind == kind::APPLICATION_COMMAND).then(|| {
        json!({ "id": ix.id.to_string(), "type": ix.kind, "name": ix.name, "command_name": ix.name.as_deref().map(|n| n.trim_start_matches('/')), "user_id": ix.user_id.to_string() }).to_string()
    });
    let flags = (c.flags & SUPPRESS_EMBEDS) | if loading { LOADING } else { 0 };
    sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, type, mentions, embeds, components, application_id, interaction, flags) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(mid)
    .bind(ch.id)
    .bind(ix.application_id)
    .bind(&content)
    .bind(message_type(ix))
    .bind(&mentions_json)
    .bind(c.embeds.clone().flatten())
    .bind(c.components.clone().flatten())
    .bind(ix.application_id)
    .bind(meta)
    .bind(flags)
    .execute(&state.db)
    .await?;
    sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?").bind(mid).bind(ch.id).execute(&state.db).await?;
    if models::is_thread(ch.kind) {
        super::threads::on_message(state, &ch, ix.application_id).await?;
    }
    let mut msg = models::load_message(state, ch.id, mid, 0).await?.ok_or(ApiError::NotFound("Message"))?;
    msg.server_id = ch.server_id.map(|s| s.to_string());
    let target = target_for(state, &ch).await?;
    state.gateway.dispatch(target.clone(), "MESSAGE_CREATE", &msg);
    if c.embeds.as_ref().is_none_or(Option::is_none) && c.flags & SUPPRESS_EMBEDS == 0 && !content.is_empty() {
        crate::embeds::spawn_for_message(state.clone(), ch.id, mid, content, target);
    }
    if !loading {
        super::reading::after_send(state.clone(), ch, mid, ix.application_id, mentions);
    }
    Ok((mid, serde_json::to_value(&msg).unwrap()))
}

/// Change a message an app sent: in the channel, or an ephemeral one.
async fn edit_reply(state: &AppState, app_id: u64, channel_id: u64, mid: u64, c: CleanMessage) -> ApiResult<Value> {
    let eph: Option<(String, u64)> = sqlx::query_as(
        "SELECT e.body, e.user_id FROM ephemeral_messages e JOIN interactions i ON i.id = e.interaction_id WHERE e.id = ? AND i.application_id = ?",
    )
    .bind(mid)
    .bind(app_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some((body, uid)) = eph {
        let mut v: Value = serde_json::from_str(&body).unwrap_or_default();
        if let Some(t) = &c.content {
            v["content"] = json!(t);
        }
        if let Some(e) = &c.embeds {
            v["embeds"] = serde_json::to_value(crate::embeds::for_client(state, e)).unwrap();
        }
        if let Some(comp) = &c.components {
            v["components"] = comp.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| json!([]));
        }
        v["flags"] = json!(v["flags"].as_u64().unwrap_or(0) as u32 & !LOADING);
        v["edited_at"] = json!(chrono::Utc::now());
        sqlx::query("UPDATE ephemeral_messages SET body = ? WHERE id = ?").bind(v.to_string()).bind(mid).execute(&state.db).await?;
        state.gateway.dispatch(Target::Users(vec![uid]), "MESSAGE_UPDATE", &v);
        return Ok(v);
    }
    let ch = models::load_channel(&state.db, channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
    let old = models::load_message(state, ch.id, mid, 0).await?.ok_or(ApiError::NotFound("Message"))?;
    if old.application_id != Some(app_id) && old.author_id != app_id {
        return Err(ApiError::forbidden("Apps can only edit their own messages."));
    }
    let was_loading = old.flags & LOADING != 0;
    let content = c.content.clone().unwrap_or(old.content.clone());
    if c.content.is_some() && !content.is_empty() {
        crate::automod::check(state, &ch, app_id, &content).await?;
    }
    let mentions = app_mentions(state, &ch, app_id, &content, c.allowed_mentions.as_ref()).await?;
    let mentions_json = (!super::reading::is_empty(&mentions)).then(|| serde_json::to_string(&mentions).unwrap());
    let embeds = match &c.embeds {
        Some(e) => e.clone(),
        None => old.embeds_json.clone(),
    };
    let comps = match &c.components {
        Some(x) => x.clone(),
        None => old.components_json.clone(),
    };
    // Finishing a "thinking..." message counts as sending it; later edits are edits.
    sqlx::query(&format!(
        "UPDATE messages SET content = ?, mentions = ?, embeds = ?, components = ?, flags = flags & ~{LOADING}{} WHERE id = ?",
        if was_loading { "" } else { ", edited_at = CURRENT_TIMESTAMP(3)" }
    ))
    .bind(&content)
    .bind(&mentions_json)
    .bind(&embeds)
    .bind(&comps)
    .bind(mid)
    .execute(&state.db)
    .await?;
    let mut msg = models::load_message(state, ch.id, mid, 0).await?.ok_or(ApiError::NotFound("Message"))?;
    msg.server_id = ch.server_id.map(|s| s.to_string());
    state.gateway.dispatch(target_for(state, &ch).await?, "MESSAGE_UPDATE", &msg);
    if was_loading {
        super::reading::after_send(state.clone(), ch, mid, app_id, mentions);
    }
    Ok(serde_json::to_value(&msg).unwrap())
}

async fn delete_reply(state: &AppState, app_id: u64, channel_id: u64, mid: u64) -> ApiResult<()> {
    let eph: Option<(u64,)> = sqlx::query_as(
        "SELECT e.user_id FROM ephemeral_messages e JOIN interactions i ON i.id = e.interaction_id WHERE e.id = ? AND i.application_id = ?",
    )
    .bind(mid)
    .bind(app_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some((uid,)) = eph {
        sqlx::query("DELETE FROM ephemeral_messages WHERE id = ?").bind(mid).execute(&state.db).await?;
        state.gateway.dispatch(Target::Users(vec![uid]), "MESSAGE_DELETE", json!({ "id": mid.to_string(), "channel_id": channel_id.to_string() }));
        return Ok(());
    }
    let ch = models::load_channel(&state.db, channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
    let old = models::load_message(state, ch.id, mid, 0).await?.ok_or(ApiError::NotFound("Message"))?;
    if old.application_id != Some(app_id) && old.author_id != app_id {
        return Err(ApiError::forbidden("Apps can only delete their own messages."));
    }
    sqlx::query("DELETE FROM messages WHERE id = ?").bind(mid).execute(&state.db).await?;
    state.gateway.dispatch(
        target_for(state, &ch).await?,
        "MESSAGE_DELETE",
        json!({ "id": mid.to_string(), "channel_id": ch.id.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) }),
    );
    Ok(())
}

/// Apply an app's answer (from the callback route or the HTTP endpoint's reply).
async fn respond(state: &AppState, ix: &IxRow, resp: Value) -> ApiResult<Option<Value>> {
    let rtype = resp["type"].as_u64().ok_or_else(|| ApiError::bad("The answer needs a type."))? as u8;
    let data = &resp["data"];
    let is_component = ix.kind == kind::MESSAGE_COMPONENT || (ix.kind == kind::MODAL_SUBMIT && ix.message_id.is_some());
    // Check everything before claiming, so a bad answer can be fixed and resent in time.
    let result = match rtype {
        callback::PONG => return Err(ApiError::bad("PONG is only for PINGs.")),
        callback::CHANNEL_MESSAGE | callback::DEFERRED_CHANNEL_MESSAGE => {
            if ix.kind == kind::AUTOCOMPLETE {
                return Err(ApiError::bad("Autocomplete needs type 8."));
            }
            let loading = rtype == callback::DEFERRED_CHANNEL_MESSAGE;
            let c = clean_app_message(state, AppMessage::from_value(data)?, !loading)?;
            let to = if loading { STATE_DEFERRED } else { STATE_ANSWERED };
            if !claim(state, ix.id, to).await? {
                return Err(ApiError::bad("This interaction has already been acknowledged or expired."));
            }
            let (mid, msg) = post_reply(state, ix, c, loading).await?;
            let eph = msg["flags"].as_u64().unwrap_or(0) as u32 & EPHEMERAL != 0;
            sqlx::query("UPDATE interactions SET original_id = ?, ephemeral = ? WHERE id = ?").bind(mid).bind(eph).bind(ix.id).execute(&state.db).await?;
            Some(msg)
        }
        callback::DEFERRED_UPDATE_MESSAGE | callback::UPDATE_MESSAGE => {
            if !is_component {
                return Err(ApiError::bad("Types 6 and 7 are only for buttons and menus."));
            }
            let mid = ix.message_id.unwrap();
            if rtype == callback::DEFERRED_UPDATE_MESSAGE {
                if !claim(state, ix.id, STATE_DEFERRED).await? {
                    return Err(ApiError::bad("This interaction has already been acknowledged or expired."));
                }
                sqlx::query("UPDATE interactions SET original_id = ? WHERE id = ?").bind(mid).bind(ix.id).execute(&state.db).await?;
                None
            } else {
                let c = clean_app_message(state, AppMessage::from_value(data)?, false)?;
                if !claim(state, ix.id, STATE_ANSWERED).await? {
                    return Err(ApiError::bad("This interaction has already been acknowledged or expired."));
                }
                sqlx::query("UPDATE interactions SET original_id = ? WHERE id = ?").bind(mid).bind(ix.id).execute(&state.db).await?;
                Some(edit_reply(state, ix.application_id, ix.channel_id, mid, c).await?)
            }
        }
        callback::AUTOCOMPLETE_RESULT => {
            if ix.kind != kind::AUTOCOMPLETE {
                return Err(ApiError::bad("Type 8 is only for autocomplete."));
            }
            let choices: Vec<Value> = data["choices"].as_array().cloned().unwrap_or_default();
            if choices.len() > 25 {
                return Err(ApiError::bad("Up to 25 choices."));
            }
            let choices: Vec<Value> = choices
                .into_iter()
                .filter_map(|c| {
                    let name: String = c["name"].as_str()?.chars().take(100).collect();
                    Some(json!({ "name": name, "value": c["value"] }))
                })
                .collect();
            if !claim(state, ix.id, STATE_ANSWERED).await? {
                return Err(ApiError::bad("This interaction has already been acknowledged or expired."));
            }
            state.gateway.dispatch(
                Target::Users(vec![ix.user_id]),
                "APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE",
                json!({ "nonce": ix.nonce, "choices": choices }),
            );
            None
        }
        callback::MODAL => {
            if !matches!(ix.kind, kind::APPLICATION_COMMAND | kind::MESSAGE_COMPONENT) {
                return Err(ApiError::bad("A modal can only answer a command or a component."));
            }
            let modal = components::clean_modal(data)?;
            if !claim(state, ix.id, STATE_ANSWERED).await? {
                return Err(ApiError::bad("This interaction has already been acknowledged or expired."));
            }
            let app = apps::load_app(state, ix.application_id).await?;
            state.gateway.dispatch(
                Target::Users(vec![ix.user_id]),
                "INTERACTION_MODAL_CREATE",
                json!({
                    "id": ix.id.to_string(), "nonce": ix.nonce, "channel_id": ix.channel_id.to_string(),
                    "application": app.map(|a| a.public_json()), "custom_id": modal["custom_id"],
                    "title": modal["title"], "components": modal["components"],
                }),
            );
            None
        }
        _ => return Err(ApiError::bad("Unknown answer type.")),
    };
    state.gateway.dispatch(Target::Users(vec![ix.user_id]), "INTERACTION_SUCCESS", json!({ "id": ix.id.to_string(), "nonce": ix.nonce }));
    Ok(result)
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    with_response: Option<bool>,
}

/// POST /interactions/{id}/{token}/callback: the app's first answer. No login: the token is the key.
pub async fn callback(
    State(state): State<AppState>,
    Path((ix_id, token)): Path<(String, String)>,
    Query(q): Query<CallbackQuery>,
    Json(body): Json<Value>,
) -> ApiResult<Response> {
    let ix = load_ix(&state, id(&ix_id)?).await?.ok_or(ApiError::NotFound("Interaction"))?;
    if !same(&ix.token, &token) {
        return Err(ApiError::NotFound("Interaction"));
    }
    let msg = respond(&state, &ix, body.clone()).await?;
    if q.with_response.unwrap_or(false) {
        return Ok(Json(json!({
            "interaction": { "id": ix.id.to_string(), "type": ix.kind, "response_message_id": msg.as_ref().and_then(|m| m["id"].as_str().map(str::to_owned)) },
            "resource": { "type": body["type"], "message": msg },
        }))
        .into_response());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// POST /webhooks/{application_id}/{token}: a follow-up message (called from webhooks::execute).
pub async fn followup(state: &AppState, app_id: &str, token: &str, raw: Value) -> ApiResult<Response> {
    let ix = by_app_token(state, id(app_id)?, token).await?;
    if ix.state == STATE_WAITING || ix.state == STATE_FAILED {
        return Err(ApiError::bad("Answer the interaction before sending follow-ups."));
    }
    let c = clean_app_message(state, AppMessage::from_value(&raw)?, true)?;
    // The first follow-up after "thinking..." replaces it, like Discord.
    if let Some(orig) = ix.original_id.filter(|_| ix.state == STATE_DEFERRED && ix.kind != kind::MESSAGE_COMPONENT) {
        if still_loading(state, orig).await? {
            let v = edit_reply(state, ix.application_id, ix.channel_id, orig, c).await?;
            return Ok(Json(v).into_response());
        }
    }
    let (_, msg) = post_reply(state, &ix, c, false).await?;
    Ok(Json(msg).into_response())
}

async fn still_loading(state: &AppState, mid: u64) -> ApiResult<bool> {
    let m: Option<(u32,)> = sqlx::query_as("SELECT flags FROM messages WHERE id = ?").bind(mid).fetch_optional(&state.db).await?;
    if let Some((f,)) = m {
        return Ok(f & LOADING != 0);
    }
    let e: Option<(String,)> = sqlx::query_as("SELECT body FROM ephemeral_messages WHERE id = ?").bind(mid).fetch_optional(&state.db).await?;
    Ok(e.and_then(|(b,)| serde_json::from_str::<Value>(&b).ok()).is_some_and(|v| v["flags"].as_u64().unwrap_or(0) as u32 & LOADING != 0))
}

/// The message a webhook-message route points at: (app or webhook id, channel, message id).
enum Owner {
    App(IxRow),
    Webhook(super::webhooks::Row),
}

async fn owner_for(state: &AppState, wid: &str, token: &str) -> ApiResult<Owner> {
    match super::webhooks::by_token(state, wid, token).await {
        Ok(w) => Ok(Owner::Webhook(w)),
        Err(ApiError::NotFound(_)) => Ok(Owner::App(by_app_token(state, id(wid)?, token).await?)),
        Err(e) => Err(e),
    }
}

fn message_ref(ix: &IxRow, mid: &str) -> ApiResult<u64> {
    if mid == "@original" {
        return ix.original_id.ok_or(ApiError::NotFound("Message"));
    }
    id(mid)
}

/// GET /webhooks/{id}/{token}/messages/{message_id} ("@original" for an interaction's first reply).
pub async fn get_message(State(state): State<AppState>, Path((wid, token, mid)): Path<(String, String, String)>) -> ApiResult<Json<Value>> {
    match owner_for(&state, &wid, &token).await? {
        Owner::App(ix) => {
            let mid = message_ref(&ix, &mid)?;
            let ch = models::load_channel(&state.db, ix.channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
            let m = message_for_app(&state, &ch, mid, ix.user_id).await?.ok_or(ApiError::NotFound("Message"))?;
            Ok(Json(m))
        }
        Owner::Webhook(w) => {
            let m = models::load_message(&state, w.channel_id, id(&mid)?, 0).await?.filter(|m| m.webhook_id == Some(w.id)).ok_or(ApiError::NotFound("Message"))?;
            Ok(Json(serde_json::to_value(m).unwrap()))
        }
    }
}

/// PATCH /webhooks/{id}/{token}/messages/{message_id}
pub async fn edit_message(State(state): State<AppState>, Path((wid, token, mid)): Path<(String, String, String)>, Json(body): Json<Value>) -> ApiResult<Json<Value>> {
    let c = clean_app_message(&state, AppMessage::from_value(&body)?, false)?;
    match owner_for(&state, &wid, &token).await? {
        Owner::App(ix) => {
            let mid = message_ref(&ix, &mid)?;
            Ok(Json(edit_reply(&state, ix.application_id, ix.channel_id, mid, c).await?))
        }
        Owner::Webhook(w) => {
            let mid = id(&mid)?;
            let old = models::load_message(&state, w.channel_id, mid, 0).await?.filter(|m| m.webhook_id == Some(w.id)).ok_or(ApiError::NotFound("Message"))?;
            if c.components.as_ref().is_some_and(Option::is_some) {
                return Err(ApiError::bad("Only apps can add buttons and menus."));
            }
            let ch = models::load_channel(&state.db, w.channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
            let content = c.content.unwrap_or(old.content);
            crate::automod::check(&state, &ch, w.creator_id, &content).await?;
            let embeds = c.embeds.unwrap_or(old.embeds_json);
            sqlx::query("UPDATE messages SET content = ?, embeds = ?, edited_at = CURRENT_TIMESTAMP(3) WHERE id = ?")
                .bind(&content)
                .bind(&embeds)
                .bind(mid)
                .execute(&state.db)
                .await?;
            let mut msg = models::load_message(&state, ch.id, mid, 0).await?.ok_or(ApiError::NotFound("Message"))?;
            msg.server_id = ch.server_id.map(|s| s.to_string());
            state.gateway.dispatch(target_for(&state, &ch).await?, "MESSAGE_UPDATE", &msg);
            Ok(Json(serde_json::to_value(msg).unwrap()))
        }
    }
}

/// DELETE /webhooks/{id}/{token}/messages/{message_id}
pub async fn delete_message(State(state): State<AppState>, Path((wid, token, mid)): Path<(String, String, String)>) -> ApiResult<StatusCode> {
    match owner_for(&state, &wid, &token).await? {
        Owner::App(ix) => {
            let mid = message_ref(&ix, &mid)?;
            delete_reply(&state, ix.application_id, ix.channel_id, mid).await?;
        }
        Owner::Webhook(w) => {
            let mid = id(&mid)?;
            models::load_message(&state, w.channel_id, mid, 0).await?.filter(|m| m.webhook_id == Some(w.id)).ok_or(ApiError::NotFound("Message"))?;
            let ch = models::load_channel(&state.db, w.channel_id).await?.ok_or(ApiError::NotFound("Channel"))?;
            sqlx::query("DELETE FROM messages WHERE id = ?").bind(mid).execute(&state.db).await?;
            state.gateway.dispatch(
                target_for(&state, &ch).await?,
                "MESSAGE_DELETE",
                json!({ "id": mid.to_string(), "channel_id": ch.id.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) }),
            );
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /channels/{id}/ephemeral/{message_id}: "Dismiss message".
pub async fn dismiss(State(state): State<AppState>, user: AuthUser, Path((channel_id, message_id)): Path<(String, String)>) -> ApiResult<StatusCode> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let n = sqlx::query("DELETE FROM ephemeral_messages WHERE id = ? AND user_id = ?").bind(mid).bind(user.id).execute(&state.db).await?.rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("Message"));
    }
    state.gateway.dispatch(Target::Users(vec![user.id]), "MESSAGE_DELETE", json!({ "id": mid.to_string(), "channel_id": cid.to_string() }));
    Ok(StatusCode::NO_CONTENT)
}

/// Every minute: forget interactions older than 15 minutes, and finish "thinking..." messages
/// the app never completed.
pub async fn cleanup_loop(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tick.tick().await;
        if !state.gateway.is_leader() {
            continue;
        }
        let stale: Vec<(u64, u64)> = sqlx::query_as(&format!(
            "SELECT i.original_id, i.channel_id FROM interactions i JOIN messages m ON m.id = i.original_id \
             WHERE i.created_at < CURRENT_TIMESTAMP(3) - INTERVAL {TOKEN_MINUTES} MINUTE AND m.flags & {LOADING}"
        ))
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        for (mid, cid) in stale {
            let _ = sqlx::query(&format!("UPDATE messages SET flags = flags & ~{LOADING}, content = 'The app didn''t finish answering.' WHERE id = ?"))
                .bind(mid)
                .execute(&state.db)
                .await;
            if let Ok(Some(ch)) = models::load_channel(&state.db, cid).await {
                if let (Ok(Some(mut m)), Ok(t)) = (models::load_message(&state, cid, mid, 0).await, target_for(&state, &ch).await) {
                    m.server_id = ch.server_id.map(|s| s.to_string());
                    state.gateway.dispatch(t, "MESSAGE_UPDATE", &m);
                }
            }
        }
        // Ephemeral messages live a little longer than their interaction so they can still be read.
        let _ = sqlx::query("DELETE FROM interactions WHERE created_at < CURRENT_TIMESTAMP(3) - INTERVAL 1 DAY")
            .execute(&state.db)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    #[test]
    fn signatures_verify_like_discord() {
        let key = ed25519_dalek::SigningKey::generate(&mut rand::rngs::OsRng);
        let app = AppRow {
            id: 1, owner_id: 2, name: "x".into(), description: String::new(), icon_url: None,
            public_key: hex::encode(key.verifying_key().to_bytes()), private_key: hex::encode(key.to_bytes()),
            interactions_url: None, bot_public: true, flags: 0, default_permissions: 0, redirect_uris: None,
            created_at: chrono::Utc::now(), has_token: false, integration_types: 1, has_secret: false,
        };
        let sig = sign(&app, "1700000000", b"{\"type\":1}").unwrap();
        let vk = VerifyingKey::from_bytes(&hex::decode(&app.public_key).unwrap().try_into().unwrap()).unwrap();
        let sig = Signature::from_bytes(&hex::decode(sig).unwrap().try_into().unwrap());
        assert!(vk.verify(b"1700000000{\"type\":1}", &sig).is_ok());
        assert!(vk.verify(b"1700000001{\"type\":1}", &sig).is_err());
    }

    #[test]
    fn checks_option_values() {
        let defs: Vec<CommandOption> = serde_json::from_value(json!([
            { "type": 3, "name": "text", "description": "t", "required": true, "max_length": 5 },
            { "type": 4, "name": "count", "description": "c", "min_value": 1, "max_value": 10 },
            { "type": 6, "name": "who", "description": "w" }
        ]))
        .unwrap();
        let run = |given: Value| {
            let (mut p, mut r, mut f) = (vec![], vec![], false);
            check_values(&defs, given.as_array().unwrap(), false, &mut p, &mut r, &mut f).map(|v| (v, r))
        };
        assert!(run(json!([{ "name": "text", "value": "hi" }])).is_ok());
        assert!(run(json!([])).is_err(), "required missing");
        assert!(run(json!([{ "name": "text", "value": "toolong" }])).is_err());
        assert!(run(json!([{ "name": "text", "value": "a" }, { "name": "count", "value": 11 }])).is_err());
        assert!(run(json!([{ "name": "text", "value": "a" }, { "name": "count", "value": 2.5 }])).is_err());
        let (_, refs) = run(json!([{ "name": "text", "value": "a" }, { "name": "who", "value": "123456789012345678" }])).unwrap();
        assert_eq!(refs, vec![(option_type::USER, 123456789012345678)]);
        assert!(run(json!([{ "name": "text", "value": "a" }, { "name": "nope", "value": 1 }])).is_err());
    }
}
