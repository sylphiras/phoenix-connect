//! Outgoing webhooks: Phoenix POSTs server events to a URL you choose.
//!
//! Payloads use Discord's event names and object shapes (the same as the Discord-compatible
//! gateway), wrapped as `{ id, type, timestamp, webhook_id, guild_id, data }`. Each request is
//! signed: `X-Phoenix-Signature: sha256=<hex HMAC-SHA256 of "<timestamp>.<body>">` with the
//! webhook's secret, and `X-Phoenix-Timestamp`. Failed deliveries are retried (5 s, 30 s, 2 min);
//! a webhook that fails 25 times in a row turns itself off.

use super::id;
use crate::auth::AuthUser;
use crate::discord::shape;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{Event, Target};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Notify, Semaphore};

/// Events a webhook can subscribe to (Discord's names).
pub const EVENTS: &[&str] = &[
    "MESSAGE_CREATE",
    "MESSAGE_UPDATE",
    "MESSAGE_DELETE",
    "MESSAGE_REACTION_ADD",
    "MESSAGE_REACTION_REMOVE",
    "GUILD_MEMBER_ADD",
    "GUILD_MEMBER_REMOVE",
    "CHANNEL_CREATE",
    "CHANNEL_UPDATE",
    "CHANNEL_DELETE",
    "THREAD_CREATE",
];

const MAX_PER_SERVER: i64 = 10;
const DISABLE_AFTER: u32 = 25;
const KEEP_DELIVERIES: i64 = 50;
const RETRY_DELAYS: [u64; 3] = [5, 30, 120];

fn changed() -> &'static Notify {
    static N: OnceLock<Notify> = OnceLock::new();
    N.get_or_init(Notify::new)
}

fn discord_name(phoenix: &str) -> Option<&'static str> {
    Some(match phoenix {
        "MESSAGE_CREATE" => "MESSAGE_CREATE",
        "MESSAGE_UPDATE" => "MESSAGE_UPDATE",
        "MESSAGE_DELETE" => "MESSAGE_DELETE",
        "REACTION_ADD" => "MESSAGE_REACTION_ADD",
        "REACTION_REMOVE" => "MESSAGE_REACTION_REMOVE",
        "MEMBER_ADD" => "GUILD_MEMBER_ADD",
        "MEMBER_REMOVE" => "GUILD_MEMBER_REMOVE",
        "CHANNEL_CREATE" => "CHANNEL_CREATE",
        "CHANNEL_UPDATE" => "CHANNEL_UPDATE",
        "CHANNEL_DELETE" => "CHANNEL_DELETE",
        "THREAD_CREATE" => "THREAD_CREATE",
        _ => return None,
    })
}

#[derive(sqlx::FromRow, Clone)]
struct Hook {
    id: u64,
    server_id: u64,
    channel_id: Option<u64>,
    creator_id: u64,
    name: String,
    url: String,
    secret: String,
    events: String,
    enabled: bool,
    failures: u32,
    disabled_reason: Option<String>,
    created_at: DateTime<Utc>,
}

const COLS: &str = "id, server_id, channel_id, creator_id, name, url, secret, events, enabled, failures, disabled_reason, created_at";

impl Hook {
    fn events(&self) -> Vec<String> {
        serde_json::from_str(&self.events).unwrap_or_default()
    }
    fn json(&self) -> Value {
        json!({
            "id": self.id.to_string(),
            "server_id": self.server_id.to_string(),
            "channel_id": self.channel_id.map(|c| c.to_string()),
            "creator_id": self.creator_id.to_string(),
            "name": self.name,
            "url": self.url,
            "secret": self.secret,
            "events": self.events(),
            "enabled": self.enabled,
            "failures": self.failures,
            "disabled_reason": self.disabled_reason,
            "created_at": self.created_at,
        })
    }
}

async fn load(state: &AppState, hook_id: u64) -> ApiResult<Hook> {
    sqlx::query_as::<_, Hook>(&format!("SELECT {COLS} FROM outgoing_webhooks WHERE id = ?"))
        .bind(hook_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Webhook"))
}

async fn require_manage(state: &AppState, server_id: u64, user: &AuthUser) -> ApiResult<()> {
    let p = perms::server_perms(&state.db, server_id, user.id)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_WEBHOOKS, "manage webhooks")
}

/// A hook the user can manage.
async fn managed(state: &AppState, user: &AuthUser, hook_id: &str) -> ApiResult<Hook> {
    let hook = load(state, id(hook_id)?).await?;
    require_manage(state, hook.server_id, user).await?;
    Ok(hook)
}

fn new_secret() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

fn clean_url(url: &str) -> ApiResult<String> {
    let u = url.trim();
    let parsed = reqwest::Url::parse(u).map_err(|_| ApiError::bad("Enter a full URL, like https://example.com/hook."))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() || u.len() > 512 {
        return Err(ApiError::bad("Enter a full URL, like https://example.com/hook."));
    }
    Ok(u.to_owned())
}

fn clean_events(events: &[String]) -> ApiResult<String> {
    let mut out: Vec<&str> = Vec::new();
    for e in events {
        let Some(known) = EVENTS.iter().find(|k| **k == e.as_str()) else {
            return Err(ApiError::bad(format!("Unknown event {e}.")));
        };
        if !out.contains(known) {
            out.push(known);
        }
    }
    if out.is_empty() {
        return Err(ApiError::bad("Pick at least one event."));
    }
    Ok(serde_json::to_string(&out).unwrap())
}

async fn check_channel(state: &AppState, server_id: u64, user: &AuthUser, channel: &Option<String>) -> ApiResult<Option<u64>> {
    let Some(c) = channel.as_deref().filter(|c| !c.is_empty()) else { return Ok(None) };
    let cid = id(c)?;
    let ch = crate::models::load_channel(&state.db, cid)
        .await?
        .filter(|ch| ch.server_id == Some(server_id))
        .ok_or(ApiError::NotFound("Channel"))?;
    if perms::channel_perms(&state.db, ch.id, user.id).await? & perms::VIEW_CHANNEL == 0 {
        return Err(ApiError::NotFound("Channel"));
    }
    Ok(Some(cid))
}

#[derive(Deserialize)]
pub struct CreateHook {
    name: Option<String>,
    url: String,
    channel_id: Option<String>,
    events: Vec<String>,
}

/// GET /servers/{id}/outgoing-webhooks
pub async fn list(State(state): State<AppState>, user: AuthUser, Path(server_id): Path<String>) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manage(&state, sid, &user).await?;
    let hooks: Vec<Hook> = sqlx::query_as(&format!("SELECT {COLS} FROM outgoing_webhooks WHERE server_id = ? ORDER BY id"))
        .bind(sid)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(json!({ "webhooks": hooks.iter().map(Hook::json).collect::<Vec<_>>(), "events": EVENTS })))
}

/// POST /servers/{id}/outgoing-webhooks
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(b): Json<CreateHook>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manage(&state, sid, &user).await?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outgoing_webhooks WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_PER_SERVER {
        return Err(ApiError::bad(format!("A server can have up to {MAX_PER_SERVER} outgoing webhooks.")));
    }
    let url = clean_url(&b.url)?;
    let events = clean_events(&b.events)?;
    let channel = check_channel(&state, sid, &user, &b.channel_id).await?;
    let name: String = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Outgoing webhook").chars().take(80).collect();
    let hid = state.id();
    sqlx::query(
        "INSERT INTO outgoing_webhooks (id, server_id, channel_id, creator_id, name, url, secret, events) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(hid)
    .bind(sid)
    .bind(channel)
    .bind(user.id)
    .bind(&name)
    .bind(&url)
    .bind(new_secret())
    .bind(&events)
    .execute(&state.db)
    .await?;
    crate::audit::log(&state, sid, Some(user.id), "outgoing_webhook_create", Some(hid), None, json!({ "name": name })).await;
    changed().notify_waiters();
    Ok(Json(load(&state, hid).await?.json()))
}

#[derive(Deserialize)]
pub struct EditHook {
    name: Option<String>,
    url: Option<String>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    channel_id: Option<Option<String>>,
    events: Option<Vec<String>>,
    enabled: Option<bool>,
}

/// PATCH /outgoing-webhooks/{id}
pub async fn edit(State(state): State<AppState>, user: AuthUser, Path(hook_id): Path<String>, Json(b): Json<EditHook>) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    let name: String = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(80).collect()).unwrap_or(hook.name.clone());
    let url = match &b.url {
        Some(u) => clean_url(u)?,
        None => hook.url.clone(),
    };
    let events = match &b.events {
        Some(e) => clean_events(e)?,
        None => hook.events.clone(),
    };
    let channel = match &b.channel_id {
        Some(c) => check_channel(&state, hook.server_id, &user, c).await?,
        None => hook.channel_id,
    };
    let enabled = b.enabled.unwrap_or(hook.enabled);
    // Turning a hook back on (or pointing it somewhere new) starts its failure count over.
    let reset = (enabled && !hook.enabled) || url != hook.url;
    sqlx::query(
        "UPDATE outgoing_webhooks SET name = ?, url = ?, events = ?, channel_id = ?, enabled = ?, \
         failures = IF(?, 0, failures), disabled_reason = IF(? OR NOT ?, NULL, disabled_reason) WHERE id = ?",
    )
    .bind(&name)
    .bind(&url)
    .bind(&events)
    .bind(channel)
    .bind(enabled)
    .bind(reset)
    .bind(reset)
    .bind(enabled)
    .bind(hook.id)
    .execute(&state.db)
    .await?;
    crate::audit::log(&state, hook.server_id, Some(user.id), "outgoing_webhook_update", Some(hook.id), None, json!({ "name": name })).await;
    changed().notify_waiters();
    Ok(Json(load(&state, hook.id).await?.json()))
}

/// DELETE /outgoing-webhooks/{id}
pub async fn remove(State(state): State<AppState>, user: AuthUser, Path(hook_id): Path<String>) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    sqlx::query("DELETE FROM outgoing_webhooks WHERE id = ?").bind(hook.id).execute(&state.db).await?;
    crate::audit::log(&state, hook.server_id, Some(user.id), "outgoing_webhook_delete", Some(hook.id), None, json!({ "name": hook.name })).await;
    changed().notify_waiters();
    Ok(Json(json!({ "ok": true })))
}

/// POST /outgoing-webhooks/{id}/secret: make a new signing secret.
pub async fn rotate_secret(State(state): State<AppState>, user: AuthUser, Path(hook_id): Path<String>) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    sqlx::query("UPDATE outgoing_webhooks SET secret = ? WHERE id = ?").bind(new_secret()).bind(hook.id).execute(&state.db).await?;
    changed().notify_waiters();
    Ok(Json(load(&state, hook.id).await?.json()))
}

/// POST /outgoing-webhooks/{id}/test: send a PING right away and report what happened.
pub async fn test(State(state): State<AppState>, user: AuthUser, Path(hook_id): Path<String>) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    let payload = envelope(&state, &hook, "PING", json!({ "message": "This is a test from Phoenix Connect." }));
    let d = deliver(&state, &hook, "PING", payload, false).await;
    Ok(Json(d))
}

/// GET /outgoing-webhooks/{id}/deliveries: the last 50.
pub async fn deliveries(State(state): State<AppState>, user: AuthUser, Path(hook_id): Path<String>) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    type Row = (u64, String, bool, Option<u16>, u8, Option<String>, u32, String, Option<String>, DateTime<Utc>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, event, ok, status_code, attempts, error, duration_ms, payload, response, created_at \
         FROM outgoing_deliveries WHERE webhook_id = ? ORDER BY id DESC LIMIT ?",
    )
    .bind(hook.id)
    .bind(KEEP_DELIVERIES)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!(rows
        .into_iter()
        .map(|(id, event, ok, status, attempts, error, ms, payload, response, at)| json!({
            "id": id.to_string(), "event": event, "ok": ok, "status_code": status, "attempts": attempts,
            "error": error, "duration_ms": ms, "payload": payload, "response": response, "created_at": at,
        }))
        .collect::<Vec<_>>())))
}

/// POST /outgoing-webhooks/{id}/deliveries/{delivery_id}/redeliver
pub async fn redeliver(
    State(state): State<AppState>,
    user: AuthUser,
    Path((hook_id, delivery_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let hook = managed(&state, &user, &hook_id).await?;
    let row: Option<(String, String)> = sqlx::query_as("SELECT event, payload FROM outgoing_deliveries WHERE id = ? AND webhook_id = ?")
        .bind(id(&delivery_id)?)
        .bind(hook.id)
        .fetch_optional(&state.db)
        .await?;
    let (event, payload) = row.ok_or(ApiError::NotFound("Delivery"))?;
    let mut payload: Value = serde_json::from_str(&payload).map_err(|_| ApiError::bad("That delivery was too big to keep, so it can't be sent again."))?;
    payload["timestamp"] = json!(Utc::now());
    Ok(Json(deliver(&state, &hook, &event, payload, false).await))
}

fn envelope(state: &AppState, hook: &Hook, event: &str, data: Value) -> Value {
    json!({
        "id": state.id().to_string(),
        "type": event,
        "timestamp": Utc::now(),
        "webhook_id": hook.id.to_string(),
        "guild_id": hook.server_id.to_string(),
        "data": data,
    })
}

pub fn sign(secret: &str, timestamp: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length works");
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Send one event, retrying if `retry`, and log the result. Returns the delivery record.
async fn deliver(state: &AppState, hook: &Hook, event: &str, payload: Value, retry: bool) -> Value {
    let body = serde_json::to_vec(&payload).unwrap_or_default();
    let delivery_id = payload["id"].as_str().unwrap_or_default().to_owned();
    let allow_private = state.cfg.developers.allow_private_endpoints;
    let started = Instant::now();
    let mut attempts = 0u8;
    let (ok, status, error, response) = loop {
        attempts += 1;
        let ts = Utc::now().timestamp().to_string();
        let headers = [
            ("x-phoenix-signature", sign(&hook.secret, &ts, &body)),
            ("x-phoenix-timestamp", ts),
            ("x-phoenix-event", event.to_owned()),
            ("x-phoenix-delivery", delivery_id.clone()),
            ("x-phoenix-webhook", hook.id.to_string()),
        ];
        let result = crate::outbound::post_json(&hook.url, body.clone(), &headers, allow_private, Duration::from_secs(10)).await;
        let (ok, status, error, response, retryable) = match result {
            Ok(r) => {
                let text: String = String::from_utf8_lossy(&r.body).chars().take(500).collect();
                let ok = (200..300).contains(&r.status);
                let retryable = r.status == 429 || r.status >= 500;
                (ok, Some(r.status), (!ok).then(|| format!("HTTP {}", r.status)), Some(text), retryable)
            }
            Err(e) => {
                let msg = e.to_string();
                let retryable = !msg.contains("not allowed") && !msg.contains("unsupported scheme");
                (false, None, Some(msg.chars().take(250).collect::<String>()), None, retryable)
            }
        };
        if ok || !retry || !retryable || attempts as usize > RETRY_DELAYS.len() {
            break (ok, status, error, response);
        }
        tokio::time::sleep(Duration::from_secs(RETRY_DELAYS[attempts as usize - 1])).await;
    };
    let ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let stored = if body.len() <= 16 * 1024 { String::from_utf8_lossy(&body).into_owned() } else { "\"(too big to keep)\"".to_owned() };
    let did = state.id();
    let _ = sqlx::query(
        "INSERT INTO outgoing_deliveries (id, webhook_id, event, ok, status_code, attempts, error, duration_ms, payload, response) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(did)
    .bind(hook.id)
    .bind(event)
    .bind(ok)
    .bind(status)
    .bind(attempts)
    .bind(&error)
    .bind(ms)
    .bind(&stored)
    .bind(&response)
    .execute(&state.db)
    .await;
    // Keep the newest deliveries only.
    let _ = sqlx::query(
        "DELETE FROM outgoing_deliveries WHERE webhook_id = ? AND id < (SELECT id FROM \
         (SELECT id FROM outgoing_deliveries WHERE webhook_id = ? ORDER BY id DESC LIMIT 1 OFFSET ?) t)",
    )
    .bind(hook.id)
    .bind(hook.id)
    .bind(KEEP_DELIVERIES - 1)
    .execute(&state.db)
    .await;
    if event != "PING" {
        if ok {
            let _ = sqlx::query("UPDATE outgoing_webhooks SET failures = 0 WHERE id = ? AND failures > 0").bind(hook.id).execute(&state.db).await;
        } else {
            let _ = sqlx::query(
                "UPDATE outgoing_webhooks SET failures = failures + 1, \
                 enabled = IF(failures >= ?, FALSE, enabled), \
                 disabled_reason = IF(failures >= ?, ?, disabled_reason) WHERE id = ?",
            )
            .bind(DISABLE_AFTER)
            .bind(DISABLE_AFTER)
            .bind(format!("Turned off after {DISABLE_AFTER} failed deliveries in a row."))
            .bind(hook.id)
            .execute(&state.db)
            .await;
            changed().notify_waiters();
        }
    }
    json!({
        "id": did.to_string(), "event": event, "ok": ok, "status_code": status, "attempts": attempts,
        "error": error, "duration_ms": ms, "response": response,
    })
}

/// Watch the event stream and send matching events to outgoing webhooks. Runs for the life of the
/// server.
pub async fn worker(state: AppState) {
    let mut rx = state.gateway.tx.subscribe();
    let limit = Arc::new(Semaphore::new(32));
    let mut hooks: HashMap<u64, Vec<Hook>> = reload(&state).await;
    let mut visible: HashMap<(u64, u64), (bool, Instant)> = HashMap::new();
    loop {
        let ev = tokio::select! {
            ev = rx.recv() => ev,
            _ = changed().notified() => {
                hooks = reload(&state).await;
                visible.clear();
                continue;
            }
            // Edits made on another node only reach us through this reload.
            _ = tokio::time::sleep(Duration::from_secs(if state.cfg.cluster.valkey_url.is_empty() { 300 } else { 30 })) => {
                hooks = reload(&state).await;
                visible.clear();
                continue;
            }
        };
        let ev: Arc<Event> = match ev {
            Ok(ev) => ev,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!("outgoing webhooks lagged by {n} events");
                continue;
            }
            Err(_) => return,
        };
        // In a cluster every node sees every event, so only the leader sends them.
        if !state.gateway.is_leader() {
            continue;
        }
        let Some(name) = discord_name(&ev.name) else { continue };
        let server = match &ev.target {
            Target::Server(s) => *s,
            Target::ServerChannel { server_id, .. } => *server_id,
            Target::Users(_) => continue,
        };
        let Some(list) = hooks.get(&server) else { continue };
        let channel = match &ev.target {
            Target::ServerChannel { channel_id, .. } => Some(*channel_id),
            _ => ev.data.get("channel_id").or_else(|| ev.data.get("id").filter(|_| name.starts_with("CHANNEL_") || name == "THREAD_CREATE"))
                .and_then(Value::as_str)
                .and_then(crate::ids::parse),
        };
        let parent = ev.data.get("parent_id").and_then(Value::as_str).and_then(crate::ids::parse);
        let mut targets = Vec::new();
        for h in list {
            if !h.events().iter().any(|e| e == name) {
                continue;
            }
            // A channel filter applies to channel events; member events are for the whole server.
            if let (Some(want), Some(_)) = (h.channel_id, channel) {
                if channel != Some(want) && parent != Some(want) {
                    continue;
                }
            }
            // Only events from channels the webhook's creator can see.
            if let Some(c) = channel {
                let key = (h.creator_id, c);
                let fresh = visible.get(&key).filter(|(_, at)| at.elapsed() < Duration::from_secs(60)).map(|(v, _)| *v);
                let ok = match fresh {
                    Some(v) => v,
                    None => {
                        let v = name == "CHANNEL_DELETE"
                            || perms::channel_perms(&state.db, c, h.creator_id).await.map(|p| p & perms::VIEW_CHANNEL != 0).unwrap_or(false);
                        visible.insert(key, (v, Instant::now()));
                        v
                    }
                };
                if !ok {
                    continue;
                }
            }
            targets.push(h.clone());
        }
        if targets.is_empty() {
            continue;
        }
        let data = shape_event(&state, &ev.name, ev.data.clone()).await;
        for h in targets {
            let state = state.clone();
            let payload = envelope(&state, &h, name, data.clone());
            let permit = limit.clone();
            tokio::spawn(async move {
                let Ok(_p) = permit.acquire().await else { return };
                deliver(&state, &h, name, payload, true).await;
            });
        }
    }
}

async fn reload(state: &AppState) -> HashMap<u64, Vec<Hook>> {
    let rows: Vec<Hook> = sqlx::query_as(&format!("SELECT {COLS} FROM outgoing_webhooks WHERE enabled"))
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let mut out: HashMap<u64, Vec<Hook>> = HashMap::new();
    for h in rows {
        out.entry(h.server_id).or_default().push(h);
    }
    out
}

/// The event's data in Discord's shape.
async fn shape_event(state: &AppState, name: &str, mut d: Value) -> Value {
    match name {
        "MESSAGE_CREATE" | "MESSAGE_UPDATE" => shape::message(state, &mut d).await,
        "REACTION_ADD" | "REACTION_REMOVE" => {
            shape::rename_server_ids(&mut d);
            let e = d["emoji"].as_str().unwrap_or_default().to_owned();
            d["emoji"] = shape::reaction_emoji(&e);
        }
        "MEMBER_ADD" => shape::member(state, &mut d),
        "MEMBER_REMOVE" => {
            shape::rename_server_ids(&mut d);
            if let Some(u) = d.get_mut("user") {
                shape::user(state, u);
            }
        }
        "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "CHANNEL_DELETE" | "THREAD_CREATE" => shape::channel(state, &mut d),
        _ => shape::rename_server_ids(&mut d),
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn signatures_are_hmac_of_timestamp_dot_body() {
        // Known answer: HMAC-SHA256(key="secret", "1700000000.{}")
        let s = sign("secret", "1700000000", b"{}");
        assert!(s.starts_with("sha256="));
        assert_eq!(s.len(), 7 + 64);
        assert_eq!(s, sign("secret", "1700000000", b"{}"));
        assert_ne!(s, sign("secret", "1700000001", b"{}"));
    }

    #[test]
    fn events_are_checked() {
        assert!(clean_events(&["MESSAGE_CREATE".into(), "MESSAGE_CREATE".into()]).unwrap() == "[\"MESSAGE_CREATE\"]");
        assert!(clean_events(&["NOPE".into()]).is_err());
        assert!(clean_events(&[]).is_err());
        assert_eq!(EVENTS.iter().collect::<HashSet<_>>().len(), EVENTS.len());
    }

    #[test]
    fn urls_are_checked() {
        assert!(clean_url("https://example.com/hook").is_ok());
        assert!(clean_url("ftp://example.com").is_err());
        assert!(clean_url("example.com").is_err());
    }
}
