//! Phase 6 privacy: device keys for end-to-end encrypted DMs and calls, the per-chat
//! encryption and disappearing-message settings, and the loop that deletes expired messages.
//!
//! The server never sees a private key or a message key. Each device publishes two public keys
//! (ECDH for receiving message keys, ECDSA for signing what it sends); clients encrypt every
//! message for every device in the chat. See docs/e2ee.md for the format.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type};
use crate::perms;
use crate::routes::channels::{target_for, visible_channel};
use crate::routes::id;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A message type: someone changed a chat's encryption or disappearing-message setting.
pub const PRIVACY_CHANGE: u8 = 40;
/// Most devices one account may have.
const MAX_DEVICES: i64 = 20;
/// Choices for disappearing messages (seconds). 0 turns them off.
pub const DISAPPEAR_CHOICES: &[u32] = &[0, 300, 3600, 28_800, 86_400, 604_800, 2_592_000];
/// Largest stored envelope (ciphertext, wrapped keys, and signature).
pub const MAX_ENVELOPE: usize = 256 * 1024;

#[derive(Serialize, sqlx::FromRow)]
pub struct Device {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::as_string")]
    pub user_id: u64,
    /// Only shown to the device's owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub identity_key: String,
    pub signing_key: String,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<DateTime<Utc>>,
}

fn valid_key(k: &str) -> bool {
    // A raw uncompressed P-256 point is 65 bytes: 88 base64 characters.
    (80..=200).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=-_".contains(&b))
}

async fn load_devices(state: &AppState, user_ids: &[u64], owner: bool) -> ApiResult<Vec<Device>> {
    let mut out = Vec::new();
    for uid in user_ids {
        let mut rows: Vec<Device> = sqlx::query_as(
            "SELECT id, user_id, name, identity_key, signing_key, created_at, last_seen_at FROM user_devices WHERE user_id = ? ORDER BY id",
        )
        .bind(uid)
        .fetch_all(&state.db)
        .await?;
        if !owner {
            for d in rows.iter_mut() {
                d.name = None;
                d.last_seen_at = None;
            }
        }
        out.extend(rows);
    }
    Ok(out)
}

/// Everyone who should hear that this user's devices changed: people they share a DM,
/// group DM, or Nest with, and their own other sessions.
async fn device_audience(state: &AppState, user_id: u64) -> ApiResult<Vec<u64>> {
    let rows: Vec<(u64,)> = sqlx::query_as(
        "SELECT DISTINCT b.user_id FROM channel_recipients a JOIN channel_recipients b ON a.channel_id = b.channel_id WHERE a.user_id = ?",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    let mut ids: Vec<u64> = rows.into_iter().map(|r| r.0).collect();
    if !ids.contains(&user_id) {
        ids.push(user_id);
    }
    Ok(ids)
}

async fn announce_devices(state: &AppState, user_id: u64, added: Option<&Device>) -> ApiResult<()> {
    let audience = device_audience(state, user_id).await?;
    state.gateway.dispatch(
        Target::Users(audience),
        "USER_DEVICES_UPDATE",
        json!({ "user_id": user_id.to_string() }),
    );
    if let Some(d) = added {
        // Tell the owner's other devices, so a device they don't recognise stands out.
        state.gateway.dispatch(
            Target::Users(vec![user_id]),
            "DEVICE_ADDED",
            json!({ "id": d.id.to_string(), "name": d.name, "created_at": d.created_at }),
        );
    }
    Ok(())
}

/// GET /users/@me/devices
pub async fn my_devices(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Device>>> {
    Ok(Json(load_devices(&state, &[user.id], true).await?))
}

#[derive(Deserialize)]
pub struct NewDevice {
    name: String,
    identity_key: String,
    signing_key: String,
}

/// POST /users/@me/devices: publish this device's public keys.
pub async fn add_device(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<NewDevice>,
) -> ApiResult<Json<Device>> {
    if !valid_key(&body.identity_key) || !valid_key(&body.signing_key) {
        return Err(ApiError::bad("Those don't look like device keys."));
    }
    let name: String = body.name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
    let name = if name.is_empty() { "Unknown device".to_owned() } else { name };
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM user_devices WHERE user_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_DEVICES {
        // Make room by forgetting the device that hasn't been seen for the longest.
        sqlx::query("DELETE FROM user_devices WHERE user_id = ? ORDER BY last_seen_at LIMIT 1")
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    let did = state.id();
    sqlx::query("INSERT INTO user_devices (id, user_id, name, identity_key, signing_key) VALUES (?, ?, ?, ?, ?)")
        .bind(did)
        .bind(user.id)
        .bind(&name)
        .bind(&body.identity_key)
        .bind(&body.signing_key)
        .execute(&state.db)
        .await?;
    let dev = load_devices(&state, &[user.id], true)
        .await?
        .into_iter()
        .find(|d| d.id == did)
        .ok_or(ApiError::NotFound("Device"))?;
    announce_devices(&state, user.id, Some(&dev)).await?;
    Ok(Json(dev))
}

/// PUT /users/@me/devices/{id}: this device is still in use (updates "last seen").
/// Answers 404 when the device was removed, so the client knows to make new keys.
pub async fn touch_device(
    State(state): State<AppState>,
    user: AuthUser,
    Path(device_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let did = id(&device_id)?;
    let n = sqlx::query("UPDATE user_devices SET last_seen_at = CURRENT_TIMESTAMP(3) WHERE id = ? AND user_id = ?")
        .bind(did)
        .bind(user.id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        let exists: Option<(u64,)> = sqlx::query_as("SELECT id FROM user_devices WHERE id = ? AND user_id = ?")
            .bind(did)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
        if exists.is_none() {
            return Err(ApiError::NotFound("Device"));
        }
    }
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /users/@me/devices/{id}: remove a device. People stop encrypting for it right away.
pub async fn remove_device(
    State(state): State<AppState>,
    user: AuthUser,
    Path(device_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let did = id(&device_id)?;
    let n = sqlx::query("DELETE FROM user_devices WHERE id = ? AND user_id = ?")
        .bind(did)
        .bind(user.id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("Device"));
    }
    announce_devices(&state, user.id, None).await?;
    state.gateway.dispatch(
        Target::Users(vec![user.id]),
        "DEVICE_REMOVED",
        json!({ "id": did.to_string() }),
    );
    Ok(Json(json!({ "ok": true })))
}

/// GET /users/{id}/devices: someone's public device keys (for safety numbers).
pub async fn user_devices(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(user_id): Path<String>,
) -> ApiResult<Json<Vec<Device>>> {
    Ok(Json(load_devices(&state, &[id(&user_id)?], false).await?))
}

/// GET /channels/{id}/devices: the public keys of every device in a DM, group DM, or Nest,
/// which is who an encrypted message is encrypted for.
pub async fn channel_devices(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Vec<Device>>> {
    let cid = id(&channel_id)?;
    let (ch, _) = visible_channel(&state, cid, user.id).await?;
    if ch.server_id.is_some() {
        return Err(ApiError::bad("Only DMs and group DMs are end-to-end encrypted."));
    }
    let ids = models::recipient_ids(&state.db, cid).await?;
    let mut devs = load_devices(&state, &ids, false).await?;
    // My own devices keep their names so I can tell them apart.
    let mine = load_devices(&state, &[user.id], true).await?;
    devs.retain(|d| d.user_id != user.id);
    devs.extend(mine);
    Ok(Json(devs))
}

#[derive(Deserialize)]
pub struct Signal {
    /// Encrypted key material; the server only passes it along.
    payload: Value,
    /// Only these people (default: everyone in the chat).
    #[serde(default)]
    to: Vec<String>,
}

/// POST /channels/{id}/e2ee/signal: pass encrypted call keys between people in a chat
/// without storing them. Used for end-to-end encrypted calls.
pub async fn signal(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<Signal>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (ch, _) = visible_channel(&state, cid, user.id).await?;
    if ch.server_id.is_some() || !ch.e2ee {
        return Err(ApiError::bad("This chat isn't end-to-end encrypted."));
    }
    if body.payload.to_string().len() > 64 * 1024 {
        return Err(ApiError::bad("That's too big."));
    }
    let mut ids = models::recipient_ids(&state.db, cid).await?;
    if !body.to.is_empty() {
        let wanted: Vec<u64> = body.to.iter().filter_map(|s| crate::ids::parse(s)).collect();
        ids.retain(|u| wanted.contains(u) || *u == user.id);
    }
    state.gateway.dispatch(
        Target::Users(ids),
        "E2EE_SIGNAL",
        json!({ "channel_id": cid.to_string(), "user_id": user.id.to_string(), "payload": body.payload }),
    );
    Ok(Json(json!({ "ok": true })))
}

/// Check an encrypted envelope's shape. The server can't check the cryptography itself.
pub fn check_envelope(v: &Value) -> ApiResult<String> {
    let ok = v.is_object()
        && v["v"].as_u64() == Some(1)
        && v["sender_device"].is_string()
        && v["iv"].is_string()
        && v["ct"].is_string()
        && v["sig"].is_string()
        && v["epk"].is_string()
        && v["keys"].as_object().is_some_and(|k| !k.is_empty() && k.len() <= 200);
    if !ok {
        return Err(ApiError::bad("That encrypted message is malformed."));
    }
    let s = v.to_string();
    if s.len() > MAX_ENVELOPE {
        return Err(ApiError::bad("That message is too long."));
    }
    Ok(s)
}

#[derive(Deserialize)]
pub struct PrivacySettings {
    e2ee: Option<bool>,
    disappear_seconds: Option<u32>,
}

/// PATCH /channels/{id}/privacy: turn end-to-end encryption (DMs and group DMs) or
/// disappearing messages (any chat) on or off.
pub async fn update_settings(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<PrivacySettings>,
) -> ApiResult<Json<models::Channel>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let private = ch.server_id.is_none();
    if !private {
        perms::require(p, perms::MANAGE_CHANNELS, "change this channel's settings")?;
    }
    let mut changes = serde_json::Map::new();
    if let Some(on) = body.e2ee {
        if !private || !matches!(ch.kind, channel_type::DM | channel_type::GROUP_DM) {
            return Err(ApiError::bad("Only DMs and group DMs can be end-to-end encrypted."));
        }
        if on != ch.e2ee {
            if on {
                // Everyone needs at least one device key, or they couldn't read anything.
                let missing: Option<(String,)> = sqlx::query_as(
                    "SELECT u.username FROM channel_recipients r JOIN users u ON u.id = r.user_id \
                     WHERE r.channel_id = ? AND NOT EXISTS (SELECT 1 FROM user_devices d WHERE d.user_id = r.user_id) LIMIT 1",
                )
                .bind(cid)
                .fetch_optional(&state.db)
                .await?;
                if let Some((name,)) = missing {
                    return Err(ApiError::bad(format!(
                        "{name} needs to open Phoenix on an updated app first, so their device has keys."
                    )));
                }
            }
            sqlx::query("UPDATE channels SET e2ee = ? WHERE id = ?")
                .bind(on)
                .bind(cid)
                .execute(&state.db)
                .await?;
            changes.insert("e2ee".into(), json!(on));
        }
    }
    if let Some(secs) = body.disappear_seconds {
        if !DISAPPEAR_CHOICES.contains(&secs) {
            return Err(ApiError::bad("Pick off, 5 minutes, 1 hour, 8 hours, 1 day, 1 week, or 30 days."));
        }
        if secs != ch.disappear_seconds {
            sqlx::query("UPDATE channels SET disappear_seconds = ? WHERE id = ?")
                .bind(secs)
                .bind(cid)
                .execute(&state.db)
                .await?;
            changes.insert("disappear_seconds".into(), json!(secs));
        }
    }
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    if changes.is_empty() {
        return Ok(Json(ch));
    }
    let target = target_for(&state, &ch).await?;
    state.gateway.dispatch(target.clone(), "CHANNEL_UPDATE", &ch);
    // A note in the chat so everyone sees what changed and who changed it.
    let mid = state.id();
    sqlx::query("INSERT INTO messages (id, channel_id, author_id, content, type) VALUES (?, ?, ?, ?, ?)")
        .bind(mid)
        .bind(cid)
        .bind(user.id)
        .bind(Value::Object(changes.clone()).to_string())
        .bind(PRIVACY_CHANGE)
        .execute(&state.db)
        .await?;
    if let Some(mut msg) = models::load_message(&state, cid, mid, user.id).await? {
        msg.server_id = ch.server_id.map(|s| s.to_string());
        state.gateway.dispatch(target, "MESSAGE_CREATE", &msg);
    }
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "channel_update",
            Some(cid),
            None,
            Value::Object(changes),
        )
        .await;
    }
    Ok(Json(ch))
}

/// Delete disappearing messages once their time is up.
pub async fn expiry_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(15));
    loop {
        tick.tick().await;
        if let Err(e) = expire_once(&state).await {
            tracing::warn!("disappearing messages: {e}");
        }
    }
}

async fn expire_once(state: &AppState) -> ApiResult<()> {
    let rows: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT id, channel_id FROM messages WHERE expires_at IS NOT NULL AND expires_at <= CURRENT_TIMESTAMP(3) ORDER BY expires_at LIMIT 500",
    )
    .fetch_all(&state.db)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut by_channel: std::collections::BTreeMap<u64, Vec<u64>> = Default::default();
    for (mid, cid) in rows {
        by_channel.entry(cid).or_default().push(mid);
    }
    for (cid, ids) in by_channel {
        let list = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let files: Vec<(u64,)> = sqlx::query_as(&format!(
            "SELECT id FROM attachments WHERE message_id IN ({list})"
        ))
        .fetch_all(&state.db)
        .await?;
        sqlx::query(&format!("DELETE FROM messages WHERE id IN ({list})"))
            .execute(&state.db)
            .await?;
        let files: Vec<u64> = files.into_iter().map(|f| f.0).collect();
        crate::routes::attachments::delete_files(state, &files).await;
        if let Some(ch) = models::load_channel(&state.db, cid).await? {
            state.gateway.dispatch(
                target_for(state, &ch).await?,
                "MESSAGE_DELETE_BULK",
                json!({
                    "ids": ids.iter().map(u64::to_string).collect::<Vec<_>>(),
                    "channel_id": cid.to_string(),
                    "server_id": ch.server_id.map(|s| s.to_string()),
                }),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert!(valid_key(&"A".repeat(88)));
        assert!(!valid_key("short"));
        assert!(!valid_key(&format!("{}<", "A".repeat(87))));
    }

    #[test]
    fn envelopes() {
        let good = json!({ "v": 1, "sender_device": "1", "iv": "x", "ct": "y", "sig": "z", "epk": "k", "keys": { "1": "w" } });
        assert!(check_envelope(&good).is_ok());
        let mut bad = good.clone();
        bad["keys"] = json!({});
        assert!(check_envelope(&bad).is_err());
        assert!(check_envelope(&json!("text")).is_err());
    }
}
