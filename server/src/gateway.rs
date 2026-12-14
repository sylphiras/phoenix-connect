//! Real-time WebSocket gateway.
//!
//! Protocol (JSON text frames, `{ "op": ..., "d": ..., "t": ... }`):
//! 1. Server sends `hello` with `heartbeat_interval` (ms).
//! 2. Client sends `identify` with `{ "token": "phx_..." }` within 10 seconds.
//! 3. Server sends `dispatch` `READY` with the user, servers, channels, roles, DMs, friends and presences.
//! 4. Client sends `heartbeat` every interval; server replies `heartbeat_ack`.
//! 5. Client may send `presence_update` with `{ "status": "online|idle|dnd|invisible" }`.
//! 6. Server sends `dispatch` events (MESSAGE_CREATE, TYPING_START, ...) as they happen.

use crate::auth::{user_for_token, AuthUser};
use crate::error::ApiResult;
use crate::models;
use crate::perms;
use crate::state::AppState;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

pub const HEARTBEAT_MS: u64 = 41_250;

#[derive(Debug, Clone)]
pub enum Target {
    /// Every member of a server.
    Server(u64),
    /// Members of a server who can see the channel.
    ServerChannel { server_id: u64, channel_id: u64 },
    /// Specific users (DMs, friends, the user themselves).
    Users(Vec<u64>),
}

#[derive(Debug)]
pub struct Event {
    pub target: Target,
    pub name: &'static str,
    pub data: Value,
}

#[derive(Default)]
struct Presence {
    status: String,
    connections: usize,
}

pub struct Gateway {
    pub(crate) tx: broadcast::Sender<Arc<Event>>,
    presence: Mutex<HashMap<u64, Presence>>,
    voice: Mutex<HashMap<u64, crate::voice::VoiceState>>,
}

impl Default for Gateway {
    fn default() -> Self {
        Self::new()
    }
}

impl Gateway {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(4096);
        Self {
            tx,
            presence: Mutex::new(HashMap::new()),
            voice: Mutex::new(HashMap::new()),
        }
    }

    pub fn dispatch(&self, target: Target, name: &'static str, data: impl serde::Serialize) {
        let data = serde_json::to_value(data).unwrap_or(Value::Null);
        let _ = self.tx.send(Arc::new(Event { target, name, data }));
    }

    pub fn is_connected(&self, user_id: u64) -> bool {
        self.presence
            .lock()
            .unwrap()
            .get(&user_id)
            .map(|p| p.connections > 0)
            .unwrap_or(false)
    }

    /// How many people have the app open right now.
    pub fn online_count(&self) -> usize {
        self.presence
            .lock()
            .unwrap()
            .values()
            .filter(|p| p.connections > 0)
            .count()
    }

    pub fn voice_state(&self, user_id: u64) -> Option<crate::voice::VoiceState> {
        self.voice.lock().unwrap().get(&user_id).cloned()
    }

    /// Read and replace a user's voice state in one step, so concurrent updates can't undo each
    /// other. Returns (previous, next).
    pub fn modify_voice_state(
        &self,
        user_id: u64,
        f: impl FnOnce(Option<&crate::voice::VoiceState>) -> Option<crate::voice::VoiceState>,
    ) -> (
        Option<crate::voice::VoiceState>,
        Option<crate::voice::VoiceState>,
    ) {
        let mut map = self.voice.lock().unwrap();
        let previous = map.get(&user_id).cloned();
        let next = f(previous.as_ref());
        match &next {
            Some(v) => {
                map.insert(user_id, v.clone());
            }
            None => {
                map.remove(&user_id);
            }
        }
        (previous, next)
    }

    /// Everyone connected to one voice channel.
    pub fn voice_states_in(&self, channel_id: &str) -> Vec<crate::voice::VoiceState> {
        self.voice
            .lock()
            .unwrap()
            .values()
            .filter(|v| v.channel_id == channel_id)
            .cloned()
            .collect()
    }

    pub fn all_voice_states(&self) -> Vec<crate::voice::VoiceState> {
        self.voice.lock().unwrap().values().cloned().collect()
    }

    /// Visible status of a user ("offline" when not connected or invisible).
    pub fn status_of(&self, user_id: u64) -> String {
        let map = self.presence.lock().unwrap();
        match map.get(&user_id) {
            Some(p) if p.connections > 0 && p.status != "invisible" => p.status.clone(),
            _ => "offline".into(),
        }
    }

    /// Returns the visible status if it changed.
    pub(crate) fn connect(&self, user_id: u64) -> Option<String> {
        let mut map = self.presence.lock().unwrap();
        let p = map.entry(user_id).or_insert_with(|| Presence {
            status: "online".into(),
            connections: 0,
        });
        p.connections += 1;
        (p.connections == 1 && p.status != "invisible").then(|| p.status.clone())
    }

    pub(crate) fn disconnect(&self, user_id: u64) -> bool {
        let mut map = self.presence.lock().unwrap();
        if let Some(p) = map.get_mut(&user_id) {
            p.connections = p.connections.saturating_sub(1);
            if p.connections == 0 {
                let was_visible = p.status != "invisible";
                map.remove(&user_id);
                return was_visible;
            }
        }
        false
    }

    pub(crate) fn set_status(&self, user_id: u64, status: &str) -> String {
        let mut map = self.presence.lock().unwrap();
        if let Some(p) = map.get_mut(&user_id) {
            p.status = status.into();
        }
        drop(map);
        self.status_of(user_id)
    }
}

pub async fn broadcast_presence(state: &AppState, user_id: u64, status: &str) {
    if let Ok(audience) = models::presence_audience(&state.db, user_id).await {
        state.gateway.dispatch(
            Target::Users(audience),
            "PRESENCE_UPDATE",
            json!({ "user_id": user_id.to_string(), "status": status }),
        );
    }
}

pub async fn handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| run(socket, state))
}

#[derive(Deserialize)]
struct ClientFrame {
    op: String,
    #[serde(default)]
    d: Value,
}

fn frame(op: &str, d: Value) -> WsMessage {
    WsMessage::Text(json!({ "op": op, "d": d }).to_string().into())
}

fn dispatch_frame(t: &str, seq: u64, d: &Value) -> WsMessage {
    WsMessage::Text(
        json!({ "op": "dispatch", "t": t, "s": seq, "d": d })
            .to_string()
            .into(),
    )
}

async fn run(socket: WebSocket, state: AppState) {
    let (mut tx, mut rx) = socket.split();
    if tx
        .send(frame(
            "hello",
            json!({ "heartbeat_interval": HEARTBEAT_MS }),
        ))
        .await
        .is_err()
    {
        return;
    }

    // Wait for identify.
    let user = match tokio::time::timeout(Duration::from_secs(10), rx.next()).await {
        Ok(Some(Ok(WsMessage::Text(text)))) => match serde_json::from_str::<ClientFrame>(&text) {
            Ok(f) if f.op == "identify" => {
                let token =
                    f.d.get("token")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                user_for_token(&state, &token).await.ok()
            }
            _ => None,
        },
        _ => None,
    };
    let Some(user) = user else {
        let _ = tx
            .send(WsMessage::Close(Some(axum::extract::ws::CloseFrame {
                code: 4004,
                reason: "Authentication failed".into(),
            })))
            .await;
        return;
    };

    // Subscribe before building READY so no events are missed.
    let mut events = state.gateway.tx.subscribe();
    let ready = match build_ready(&state, &user).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("READY failed for {}: {e}", user.id);
            return;
        }
    };
    let mut servers: HashSet<u64> = ready["servers"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s["id"].as_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    // Bots without the Message Content intent only see text that's meant for them.
    let redact = user.bot && !crate::routes::apps::has_message_content(&state, user.id).await;
    let mut ready = ready;
    if user.bot {
        if let Ok(Some(app)) = crate::routes::apps::load_app(&state, user.id).await {
            ready["application"] = json!({ "id": app.id.to_string(), "flags": app.flags });
        }
    }
    let mut seq = 1u64;
    if tx.send(dispatch_frame("READY", seq, &ready)).await.is_err() {
        return;
    }
    if let Some(status) = state.gateway.connect(user.id) {
        broadcast_presence(&state, user.id, &status).await;
    }

    let mut visible_cache: HashMap<u64, bool> = HashMap::new();
    let mut last_beat = tokio::time::Instant::now();
    let mut check = tokio::time::interval(Duration::from_secs(15));

    loop {
        tokio::select! {
            msg = rx.next() => {
                let Some(Ok(msg)) = msg else { break };
                match msg {
                    WsMessage::Text(text) => {
                        let Ok(f) = serde_json::from_str::<ClientFrame>(&text) else { continue };
                        match f.op.as_str() {
                            "heartbeat" => {
                                last_beat = tokio::time::Instant::now();
                                if tx.send(frame("heartbeat_ack", Value::Null)).await.is_err() { break; }
                            }
                            "voice_state_update" => {
                                if let Ok(upd) = serde_json::from_value::<crate::voice::VoiceStateUpdate>(f.d.clone()) {
                                    if let Err(e) = crate::voice::update_state(&state, user.id, upd).await {
                                        let _ = tx.send(frame("error", json!({ "op": "voice_state_update", "message": e.to_string() }))).await;
                                    }
                                }
                            }
                            "presence_update" => {
                                let status = f.d.get("status").and_then(Value::as_str).unwrap_or("online");
                                if ["online", "idle", "dnd", "invisible"].contains(&status) {
                                    let visible = state.gateway.set_status(user.id, status);
                                    broadcast_presence(&state, user.id, &visible).await;
                                }
                            }
                            _ => {}
                        }
                    }
                    WsMessage::Close(_) => break,
                    _ => {}
                }
            }
            ev = events.recv() => {
                let ev = match ev {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("gateway client {} lagged by {n} events", user.id);
                        continue;
                    }
                    Err(_) => break,
                };
                if !wants(&state, &user, &servers, &mut visible_cache, &ev).await {
                    continue;
                }
                track_membership(user.id, &mut servers, &mut visible_cache, &ev);
                // Session revoked (logout everywhere / ban).
                if ev.name == "SESSION_INVALIDATE" {
                    break;
                }
                seq += 1;
                let sent = if redact && matches!(ev.name, "MESSAGE_CREATE" | "MESSAGE_UPDATE") {
                    let mut data = ev.data.clone();
                    crate::routes::apps::redact_for_bot(&mut data, user.id);
                    tx.send(dispatch_frame(ev.name, seq, &data)).await
                } else {
                    tx.send(dispatch_frame(ev.name, seq, &ev.data)).await
                };
                if sent.is_err() { break; }
            }
            _ = check.tick() => {
                if last_beat.elapsed() > Duration::from_millis(HEARTBEAT_MS * 2) {
                    break;
                }
            }
        }
    }

    if state.gateway.disconnect(user.id) {
        broadcast_presence(&state, user.id, "offline").await;
    }
    // When their last connection closes, they've left any call.
    if !state.gateway.is_connected(user.id) {
        if state.gateway.voice_state(user.id).is_some() {
            let _ = crate::voice::update_state(
                &state,
                user.id,
                crate::voice::VoiceStateUpdate {
                    channel_id: None,
                    self_mute: false,
                    self_deaf: false,
                    self_video: false,
                    self_stream: false,
                    self_captions: false,
                },
            )
            .await;
        }
    }
}

pub(crate) async fn wants(
    state: &AppState,
    user: &AuthUser,
    servers: &HashSet<u64>,
    cache: &mut HashMap<u64, bool>,
    ev: &Event,
) -> bool {
    match &ev.target {
        Target::Users(ids) => ids.contains(&user.id),
        Target::Server(id) => servers.contains(id),
        Target::ServerChannel {
            server_id,
            channel_id,
        } => {
            if !servers.contains(server_id) {
                return false;
            }
            if let Some(v) = cache.get(channel_id) {
                return *v;
            }
            let v = perms::channel_perms(&state.db, *channel_id, user.id)
                .await
                .map(|p| p & perms::VIEW_CHANNEL != 0)
                .unwrap_or(false);
            cache.insert(*channel_id, v);
            v
        }
    }
}

pub(crate) fn track_membership(
    me: u64,
    servers: &mut HashSet<u64>,
    cache: &mut HashMap<u64, bool>,
    ev: &Event,
) {
    let id_of = |k: &str| {
        ev.data
            .get(k)
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u64>().ok())
    };
    match ev.name {
        "SERVER_CREATE" => {
            if let Some(id) = id_of("id") {
                servers.insert(id);
            }
        }
        "SERVER_DELETE" => {
            if let Some(id) = id_of("id") {
                servers.remove(&id);
            }
        }
        // Anything that can change who sees what: drop cached visibility.
        "CHANNEL_CREATE"
        | "CHANNEL_UPDATE"
        | "CHANNEL_DELETE"
        | "ROLE_CREATE"
        | "ROLE_UPDATE"
        | "ROLE_DELETE"
        | "MEMBER_UPDATE"
        | "THREAD_CREATE"
        | "THREAD_UPDATE"
        | "THREAD_DELETE"
        | "THREAD_MEMBERS_UPDATE" => cache.clear(),
        "MEMBER_REMOVE" => {
            let uid = ev
                .data
                .get("user")
                .and_then(|u| u.get("id"))
                .and_then(Value::as_str);
            if uid == Some(&me.to_string()) {
                if let Some(id) = id_of("server_id") {
                    servers.remove(&id);
                }
            }
        }
        _ => {}
    }
}

/// Everything a client needs to render on connect.
pub async fn build_ready(state: &AppState, user: &AuthUser) -> ApiResult<Value> {
    let db = &state.db;
    let me = models::load_me(db, user.id).await?;
    let server_ids: Vec<(u64,)> =
        sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at")
            .bind(user.id)
            .fetch_all(db)
            .await?;
    let mut servers = Vec::new();
    for (sid,) in server_ids {
        if let Some(v) = server_payload(state, sid, user.id).await? {
            servers.push(v);
        }
    }
    let dm_ids: Vec<(u64,)> = sqlx::query_as(
        "SELECT c.id FROM channel_recipients r JOIN channels c ON c.id = r.channel_id WHERE r.user_id = ? \
         ORDER BY COALESCE(c.last_message_id, c.id) DESC",
    )
    .bind(user.id)
    .fetch_all(db)
    .await?;
    let mut dms = Vec::new();
    for (cid,) in dm_ids {
        if let Some(c) = models::load_channel(db, cid).await? {
            dms.push(c);
        }
    }
    let relationships = crate::routes::users::relationships_json(state, user.id).await?;
    let audience = models::presence_audience(db, user.id).await?;
    let presences: Vec<Value> = audience
        .into_iter()
        .filter(|id| *id != user.id)
        .map(|id| json!({ "user_id": id.to_string(), "status": state.gateway.status_of(id) }))
        .filter(|p| p["status"] != "offline")
        .collect();
    Ok(json!({
        "user": me,
        "servers": servers,
        "dms": dms,
        "relationships": relationships,
        "presences": presences,
        "voice_states": crate::voice::visible_states(state, user.id).await,
        "read_states": crate::routes::reading::read_states(state, user.id).await?,
        "voice_enabled": state.cfg.voice.enabled,
        "transcription": {
            "enabled": state.cfg.transcription.enabled,
            "live_captions": state.cfg.transcription.enabled && state.cfg.transcription.live_captions,
        },
        "instance": { "name": state.cfg.server.instance_name, "version": env!("CARGO_PKG_VERSION") },
    }))
}

/// A server with the channels this user can see and all roles.
pub async fn server_payload(
    state: &AppState,
    server_id: u64,
    user_id: u64,
) -> ApiResult<Option<Value>> {
    let db = &state.db;
    let Some(server) = models::load_server(db, server_id).await? else {
        return Ok(None);
    };
    let mut channels = Vec::new();
    for ch in models::load_server_channels(db, server_id).await? {
        if perms::channel_perms(db, ch.id, user_id).await? & perms::VIEW_CHANNEL != 0 {
            channels.push(ch);
        }
    }
    let mut threads = Vec::new();
    for t in models::load_active_threads(db, server_id).await? {
        if perms::channel_perms(db, t.id, user_id).await? & perms::VIEW_CHANNEL != 0 {
            threads.push(t);
        }
    }
    let joined: Vec<(u64,)> = sqlx::query_as(
        "SELECT tm.channel_id FROM thread_members tm JOIN channels c ON c.id = tm.channel_id WHERE c.server_id = ? AND tm.user_id = ?",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_all(db)
    .await?;
    let roles = models::load_roles(db, server_id).await?;
    let member = models::load_member(db, server_id, user_id).await?;
    let my_perms = perms::server_perms(db, server_id, user_id)
        .await?
        .unwrap_or(0);
    let mut v = serde_json::to_value(server).unwrap();
    v["channels"] = serde_json::to_value(channels).unwrap();
    v["roles"] = serde_json::to_value(roles).unwrap();
    v["threads"] = serde_json::to_value(threads).unwrap();
    v["joined_threads"] = json!(joined
        .into_iter()
        .map(|j| j.0.to_string())
        .collect::<Vec<_>>());
    v["member"] = serde_json::to_value(member).unwrap();
    v["permissions"] = json!(my_perms.to_string());
    v["emojis"] = serde_json::to_value(crate::routes::expression::load_emojis(db, server_id).await?).unwrap();
    v["stickers"] = serde_json::to_value(crate::routes::stickers::load_stickers(db, server_id).await?).unwrap();
    v["soundboard_sounds"] = serde_json::to_value(crate::routes::stickers::load_sounds(db, server_id).await?).unwrap();
    Ok(Some(v))
}
