//! Real-time WebSocket gateway.
//!
//! Protocol (JSON text frames, `{ "op": ..., "d": ..., "t": ... }`):
//! 1. Server sends `hello` with `heartbeat_interval` (ms).
//! 2. Client sends `identify` with `{ "token": "phx_..." }` within 10 seconds.
//! 3. Server sends `dispatch` `READY` with the user, servers, channels, roles, DMs, friends and presences.
//! 4. Client sends `heartbeat` every interval; server replies `heartbeat_ack`.
//! 5. Client may send `presence_update` with `{ "status": "online|idle|dnd|invisible", "activities"?: [...] }`.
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
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc};

pub const HEARTBEAT_MS: u64 = 41_250;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Target {
    /// Every member of a server.
    Server(u64),
    /// Members of a server who can see the channel.
    ServerChannel { server_id: u64, channel_id: u64 },
    /// Specific users (DMs, friends, the user themselves).
    Users(Vec<u64>),
}

impl Target {
    fn server_id(&self) -> Option<u64> {
        match self {
            Target::Server(server_id) | Target::ServerChannel { server_id, .. } => Some(*server_id),
            Target::Users(_) => None,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Event {
    pub target: Target,
    pub name: Cow<'static, str>,
    pub data: Value,
}

#[derive(Default)]
struct Presence {
    status: String,
    connections: usize,
    /// What they're doing, as set by their client (a game, a stream...).
    activities: Vec<Value>,
}

/// One person's status and client activities on some node.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemotePresence {
    pub status: String,
    #[serde(default)]
    pub activities: Vec<Value>,
}

/// What another node told us about itself.
struct RemoteNode {
    last_seen: Instant,
    /// Everyone with the app open on that node.
    presence: HashMap<u64, RemotePresence>,
}

/// A node that has said nothing for this long is treated as gone.
pub const NODE_TIMEOUT: Duration = Duration::from_secs(35);

pub struct Gateway {
    pub(crate) tx: broadcast::Sender<Arc<Event>>,
    /// People connected to this node.
    presence: Mutex<HashMap<u64, Presence>>,
    /// Voice states for the whole cluster (kept in step over the bus).
    voice: Mutex<HashMap<u64, crate::voice::VoiceState>>,
    /// Other nodes, when running as a cluster.
    remote: Mutex<HashMap<u16, RemoteNode>>,
    /// Sends to the cluster bus. Unset when this is the only node.
    bus: OnceLock<mpsc::UnboundedSender<crate::cluster::BusMsg>>,
    /// This node runs the once-per-cluster background jobs.
    leader: AtomicBool,
    node_id: AtomicU16,
    /// People whose last connection here closed while another node still had them. If that node
    /// then reports them gone, we announce them offline (it may have checked before we did).
    deferred_offline: Mutex<HashMap<u64, Instant>>,
    /// Activities the server itself sets (Spotify listening), by user then source.
    server_activities: Mutex<HashMap<u64, HashMap<String, Value>>>,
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
            remote: Mutex::new(HashMap::new()),
            bus: OnceLock::new(),
            leader: AtomicBool::new(true),
            node_id: AtomicU16::new(0),
            deferred_offline: Mutex::new(HashMap::new()),
            server_activities: Mutex::new(HashMap::new()),
        }
    }

    /// Send an event to everyone it's for, on every node.
    pub fn dispatch(&self, target: Target, name: &'static str, data: impl serde::Serialize) {
        let data = serde_json::to_value(data).unwrap_or(Value::Null);
        let ev = Arc::new(Event {
            target,
            name: Cow::Borrowed(name),
            data,
        });
        self.publish(crate::cluster::BusMsg::Event(ev.clone()));
        let _ = self.tx.send(ev);
    }

    /// An event that another node dispatched.
    pub(crate) fn deliver_remote(&self, ev: Event) {
        let _ = self.tx.send(Arc::new(ev));
    }

    pub(crate) fn attach_bus(
        &self,
        node_id: u16,
        tx: mpsc::UnboundedSender<crate::cluster::BusMsg>,
    ) {
        self.node_id.store(node_id, Ordering::Relaxed);
        let _ = self.bus.set(tx);
    }

    pub fn node_id(&self) -> u16 {
        self.node_id.load(Ordering::Relaxed)
    }

    pub fn clustered(&self) -> bool {
        self.bus.get().is_some()
    }

    fn publish(&self, msg: crate::cluster::BusMsg) {
        if let Some(bus) = self.bus.get() {
            let _ = bus.send(msg);
        }
    }

    pub(crate) fn publish_hello(&self) {
        self.publish(crate::cluster::BusMsg::Hello);
    }

    pub(crate) fn publish_heartbeat(&self) {
        self.publish(crate::cluster::BusMsg::Heartbeat {
            presence: self.local_presence(),
        });
    }

    pub(crate) fn publish_voice_snapshot(&self) {
        let states: Vec<(u64, crate::voice::VoiceState)> = self
            .voice
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let activities = self.server_activity_snapshot();
        if !states.is_empty() || !activities.is_empty() {
            self.publish(crate::cluster::BusMsg::VoiceSnapshot { states, activities });
        }
    }

    /// True on the one node that runs cleanup, reminders and auto-archive (always true alone).
    pub fn is_leader(&self) -> bool {
        self.leader.load(Ordering::Relaxed)
    }

    pub(crate) fn set_leader(&self, v: bool) {
        if self.leader.swap(v, Ordering::Relaxed) != v {
            tracing::info!(
                "node {} {} the cluster leader",
                self.node_id(),
                if v { "is now" } else { "is no longer" }
            );
        }
    }

    /// Other live nodes, with how many people each has connected.
    pub fn cluster_nodes(&self) -> Vec<(u16, usize)> {
        let remote = self.remote.lock().unwrap();
        let mut out: Vec<(u16, usize)> = remote
            .iter()
            .map(|(id, n)| (*id, n.presence.len()))
            .collect();
        out.push((self.node_id(), self.presence.lock().unwrap().len()));
        out.sort();
        out
    }

    fn remote_status(&self, user_id: u64) -> Option<String> {
        self.remote_presence_of(user_id).map(|p| p.status)
    }

    fn remote_presence_of(&self, user_id: u64) -> Option<RemotePresence> {
        self.remote
            .lock()
            .unwrap()
            .values()
            .find_map(|n| n.presence.get(&user_id).cloned())
    }

    /// What someone is doing right now: their clients' activities (games, streams) and any the
    /// server adds (Spotify). Empty when they're offline or invisible.
    pub fn activities_of(&self, user_id: u64) -> Vec<Value> {
        if self.status_of(user_id) == "offline" {
            return Vec::new();
        }
        let local = {
            let map = self.presence.lock().unwrap();
            map.get(&user_id)
                .filter(|p| p.connections > 0)
                .map(|p| p.activities.clone())
        };
        let mut out = local
            .or_else(|| self.remote_presence_of(user_id).map(|p| p.activities))
            .unwrap_or_default();
        if let Some(extra) = self.server_activities.lock().unwrap().get(&user_id) {
            let mut sources: Vec<_> = extra.iter().collect();
            sources.sort_by(|a, b| a.0.cmp(b.0));
            out.extend(sources.into_iter().map(|(_, v)| v.clone()));
        }
        out
    }

    /// Set or clear an activity that the server manages for someone (e.g. "spotify").
    /// Returns true if it changed.
    pub fn set_server_activity(&self, user_id: u64, source: &str, activity: Option<Value>) -> bool {
        let changed = self.apply_server_activity(user_id, source, activity.clone());
        if changed {
            self.publish(crate::cluster::BusMsg::ServerActivity {
                user_id,
                source: source.to_owned(),
                activity,
            });
        }
        changed
    }

    pub(crate) fn apply_server_activity(
        &self,
        user_id: u64,
        source: &str,
        activity: Option<Value>,
    ) -> bool {
        let mut map = self.server_activities.lock().unwrap();
        let entry = map.entry(user_id).or_default();
        let changed = match &activity {
            Some(a) => entry.get(source) != Some(a),
            None => entry.contains_key(source),
        };
        match activity {
            Some(a) => {
                entry.insert(source.to_owned(), a);
            }
            None => {
                entry.remove(source);
            }
        }
        if entry.is_empty() {
            map.remove(&user_id);
        }
        changed
    }

    /// People the server manages activities for, with their sources.
    pub fn server_activity_users(&self, source: &str) -> Vec<u64> {
        self.server_activities
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, m)| m.contains_key(source))
            .map(|(u, _)| *u)
            .collect()
    }

    pub fn is_connected(&self, user_id: u64) -> bool {
        let local = self
            .presence
            .lock()
            .unwrap()
            .get(&user_id)
            .map(|p| p.connections > 0)
            .unwrap_or(false);
        local || self.remote_status(user_id).is_some()
    }

    /// How many people have the app open right now, across the cluster.
    pub fn online_count(&self) -> usize {
        let mut users: HashSet<u64> = self
            .presence
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, p)| p.connections > 0)
            .map(|(id, _)| *id)
            .collect();
        for n in self.remote.lock().unwrap().values() {
            users.extend(n.presence.keys().copied());
        }
        users.len()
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
        drop(map);
        self.publish(crate::cluster::BusMsg::Voice {
            user_id,
            state: next.clone(),
        });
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
        let local = {
            let map = self.presence.lock().unwrap();
            map.get(&user_id)
                .filter(|p| p.connections > 0)
                .map(|p| p.status.clone())
        };
        match local.or_else(|| self.remote_status(user_id)) {
            Some(s) if s != "invisible" => s,
            _ => "offline".into(),
        }
    }

    /// Returns the visible status if the user just came online (on any node).
    pub(crate) fn connect(&self, user_id: u64) -> Option<String> {
        let elsewhere = self.remote_presence_of(user_id);
        let mut map = self.presence.lock().unwrap();
        let p = map.entry(user_id).or_insert_with(|| Presence {
            // Keep the status they already have on another node (Do Not Disturb, Invisible...).
            status: elsewhere
                .as_ref()
                .map(|e| e.status.clone())
                .unwrap_or_else(|| "online".into()),
            connections: 0,
            activities: elsewhere
                .as_ref()
                .map(|e| e.activities.clone())
                .unwrap_or_default(),
        });
        p.connections += 1;
        let first = p.connections == 1;
        let status = p.status.clone();
        let activities = p.activities.clone();
        drop(map);
        if first {
            self.publish(crate::cluster::BusMsg::Presence {
                user_id,
                status: Some(status.clone()),
                activities,
            });
        }
        (first && elsewhere.is_none() && status != "invisible").then_some(status)
    }

    /// Returns true if the user just went offline everywhere and was visible.
    pub(crate) fn disconnect(&self, user_id: u64) -> bool {
        let mut map = self.presence.lock().unwrap();
        let Some(p) = map.get_mut(&user_id) else {
            return false;
        };
        p.connections = p.connections.saturating_sub(1);
        if p.connections > 0 {
            return false;
        }
        let was_visible = p.status != "invisible";
        map.remove(&user_id);
        drop(map);
        self.publish(crate::cluster::BusMsg::Presence {
            user_id,
            status: None,
            activities: Vec::new(),
        });
        if !was_visible {
            return false;
        }
        if self.remote_status(user_id).is_some() {
            let mut d = self.deferred_offline.lock().unwrap();
            d.retain(|_, at| at.elapsed() < Duration::from_secs(10));
            d.insert(user_id, Instant::now());
            return false;
        }
        true
    }

    /// Change someone's status, and their activities when given. Returns the visible status.
    pub(crate) fn set_status(&self, user_id: u64, status: &str, activities: Option<Vec<Value>>) -> String {
        let mut map = self.presence.lock().unwrap();
        let mut current = Vec::new();
        if let Some(p) = map.get_mut(&user_id) {
            p.status = status.into();
            if let Some(a) = activities {
                p.activities = a;
            }
            current = p.activities.clone();
        }
        drop(map);
        self.publish(crate::cluster::BusMsg::Presence {
            user_id,
            status: Some(status.into()),
            activities: current,
        });
        self.status_of(user_id)
    }

    /// Everyone connected to this node and their status, for heartbeats to other nodes.
    pub(crate) fn local_presence(&self) -> Vec<(u64, RemotePresence)> {
        self.presence
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, p)| p.connections > 0)
            .map(|(id, p)| {
                (
                    *id,
                    RemotePresence {
                        status: p.status.clone(),
                        activities: p.activities.clone(),
                    },
                )
            })
            .collect()
    }

    /// Server-managed activities, for a node that just joined.
    pub(crate) fn server_activity_snapshot(&self) -> Vec<(u64, String, Value)> {
        let map = self.server_activities.lock().unwrap();
        map.iter()
            .flat_map(|(u, m)| m.iter().map(move |(s, v)| (*u, s.clone(), v.clone())))
            .collect()
    }

    /// Another node said it's alive (and, with a snapshot, exactly who is connected there).
    pub(crate) fn remote_heartbeat(
        &self,
        node: u16,
        snapshot: Option<Vec<(u64, RemotePresence)>>,
    ) {
        let mut remote = self.remote.lock().unwrap();
        let n = remote.entry(node).or_insert_with(|| RemoteNode {
            last_seen: Instant::now(),
            presence: HashMap::new(),
        });
        n.last_seen = Instant::now();
        if let Some(snap) = snapshot {
            n.presence = snap.into_iter().collect();
        }
    }

    /// Another node's user connected, disconnected or changed status. Returns true when this
    /// node should announce them offline.
    pub(crate) fn remote_presence(
        &self,
        node: u16,
        user_id: u64,
        status: Option<String>,
        activities: Vec<Value>,
    ) -> bool {
        let gone = status.is_none();
        {
            let mut remote = self.remote.lock().unwrap();
            let n = remote.entry(node).or_insert_with(|| RemoteNode {
                last_seen: Instant::now(),
                presence: HashMap::new(),
            });
            n.last_seen = Instant::now();
            match &status {
                Some(s) => {
                    n.presence.insert(
                        user_id,
                        RemotePresence {
                            status: s.clone(),
                            activities: activities.clone(),
                        },
                    );
                }
                None => {
                    n.presence.remove(&user_id);
                }
            }
        }
        // Status is per person, not per device: follow a change made on another node.
        if let Some(s) = status {
            if let Some(p) = self.presence.lock().unwrap().get_mut(&user_id) {
                p.status = s;
                p.activities = activities;
            }
        }
        if !gone {
            self.deferred_offline.lock().unwrap().remove(&user_id);
            return false;
        }
        let deferred = self
            .deferred_offline
            .lock()
            .unwrap()
            .remove(&user_id)
            .is_some_and(|at| at.elapsed() < Duration::from_secs(10));
        deferred && !self.is_connected(user_id)
    }

    pub(crate) fn remote_voice(&self, user_id: u64, state: Option<crate::voice::VoiceState>) {
        let mut map = self.voice.lock().unwrap();
        match state {
            Some(v) => {
                map.insert(user_id, v);
            }
            None => {
                map.remove(&user_id);
            }
        }
    }

    /// Forget nodes that stopped talking. Returns the people who were only connected there.
    pub(crate) fn prune_nodes(&self) -> Vec<u64> {
        let dead: Vec<RemoteNode> = {
            let mut remote = self.remote.lock().unwrap();
            let ids: Vec<u16> = remote
                .iter()
                .filter(|(_, n)| n.last_seen.elapsed() > NODE_TIMEOUT)
                .map(|(id, _)| *id)
                .collect();
            ids.into_iter()
                .filter_map(|id| remote.remove(&id))
                .collect()
        };
        let mut gone = Vec::new();
        for n in dead {
            for (uid, p) in n.presence {
                if p.status != "invisible" && !self.is_connected(uid) {
                    gone.push(uid);
                }
            }
        }
        gone
    }
}

pub async fn broadcast_presence(state: &AppState, user_id: u64, status: &str) {
    if let Ok(audience) = models::presence_audience(&state.db, user_id).await {
        let activities = if status == "offline" {
            Vec::new()
        } else {
            state.gateway.activities_of(user_id)
        };
        state.gateway.dispatch(
            Target::Users(audience),
            "PRESENCE_UPDATE",
            json!({ "user_id": user_id.to_string(), "status": status, "activities": activities }),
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
    let mut shard: Option<Shard> = None;
    let user = match tokio::time::timeout(Duration::from_secs(10), rx.next()).await {
        Ok(Some(Ok(WsMessage::Text(text)))) => match serde_json::from_str::<ClientFrame>(&text) {
            Ok(f) if f.op == "identify" => {
                let token =
                    f.d.get("token")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                match Shard::parse(f.d.get("shard")) {
                    Ok(s) => {
                        shard = s;
                        user_for_token(&state, &token).await.ok()
                    }
                    Err(()) => {
                        let _ = tx
                            .send(WsMessage::Close(Some(axum::extract::ws::CloseFrame {
                                code: 4010,
                                reason: "Invalid shard".into(),
                            })))
                            .await;
                        return;
                    }
                }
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
        Ok(mut r) => {
            if let Some(sh) = shard {
                sh.filter_ready(&mut r);
            }
            r
        }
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
                                let current = state.gateway.status_of(user.id);
                                let status = f.d.get("status").and_then(Value::as_str)
                                    .unwrap_or(if current == "offline" { "online" } else { current.as_str() })
                                    .to_owned();
                                let activities = f.d.get("activities").map(crate::activity::sanitize_all);
                                if ["online", "idle", "dnd", "invisible"].contains(&status.as_str()) {
                                    let visible = state.gateway.set_status(user.id, &status, activities);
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
                if !shard.map(|sh| sh.wants(&ev.target)).unwrap_or(true)
                    || !wants(&state, &user, &servers, &mut visible_cache, &ev).await
                {
                    continue;
                }
                track_membership(user.id, &mut servers, &mut visible_cache, &ev);
                // Session revoked (logout everywhere / ban).
                if ev.name == "SESSION_INVALIDATE" {
                    break;
                }
                seq += 1;
                let sent = if redact && matches!(&*ev.name, "MESSAGE_CREATE" | "MESSAGE_UPDATE") {
                    let mut data = ev.data.clone();
                    crate::routes::apps::redact_for_bot(&mut data, user.id);
                    tx.send(dispatch_frame(&*ev.name, seq, &data)).await
                } else {
                    tx.send(dispatch_frame(&*ev.name, seq, &ev.data)).await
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

/// Discord-style gateway sharding for large bots: `identify` with `"shard": [shard_id, num_shards]`
/// and this connection only gets servers where `(server_id >> 22) % num_shards == shard_id`.
/// DMs and other events that aren't about a server go to shard 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shard {
    pub id: u64,
    pub count: u64,
}

/// The most shards one identify may ask for.
pub const MAX_SHARDS: u64 = 4096;

impl Shard {
    fn parse(v: Option<&Value>) -> Result<Option<Shard>, ()> {
        let Some(v) = v.filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let arr = v.as_array().ok_or(())?;
        let (Some(id), Some(count)) = (
            arr.first().and_then(Value::as_u64),
            arr.get(1).and_then(Value::as_u64),
        ) else {
            return Err(());
        };
        if arr.len() != 2 || count == 0 || count > MAX_SHARDS || id >= count {
            return Err(());
        }
        Ok(Some(Shard { id, count }))
    }

    pub fn for_server(server_id: u64, count: u64) -> u64 {
        (server_id >> 22) % count.max(1)
    }

    fn wants(&self, target: &Target) -> bool {
        match target.server_id() {
            Some(sid) => Shard::for_server(sid, self.count) == self.id,
            None => self.id == 0,
        }
    }

    fn filter_ready(&self, ready: &mut Value) {
        if let Some(list) = ready["servers"].as_array_mut() {
            list.retain(|s| {
                s["id"]
                    .as_str()
                    .and_then(|id| id.parse::<u64>().ok())
                    .map(|sid| Shard::for_server(sid, self.count) == self.id)
                    .unwrap_or(false)
            });
        }
        if self.id != 0 {
            ready["dms"] = json!([]);
        }
        ready["shard"] = json!([self.id, self.count]);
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
    match ev.name.as_ref() {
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
        .map(|id| json!({
            "user_id": id.to_string(),
            "status": state.gateway.status_of(id),
            "activities": state.gateway.activities_of(id),
        }))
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
    v["emojis"] =
        serde_json::to_value(crate::routes::expression::load_emojis(db, server_id).await?).unwrap();
    v["stickers"] =
        serde_json::to_value(crate::routes::stickers::load_stickers(db, server_id).await?).unwrap();
    v["soundboard_sounds"] =
        serde_json::to_value(crate::routes::stickers::load_sounds(db, server_id).await?).unwrap();
    Ok(Some(v))
}

#[cfg(test)]
mod shard_tests {
    use super::*;

    #[test]
    fn parses_shards() {
        assert_eq!(Shard::parse(None), Ok(None));
        assert_eq!(Shard::parse(Some(&json!(null))), Ok(None));
        assert_eq!(
            Shard::parse(Some(&json!([1, 4]))),
            Ok(Some(Shard { id: 1, count: 4 }))
        );
        assert!(Shard::parse(Some(&json!([4, 4]))).is_err());
        assert!(Shard::parse(Some(&json!([0, 0]))).is_err());
        assert!(Shard::parse(Some(&json!("0,1"))).is_err());
        assert!(Shard::parse(Some(&json!([0, 1, 2]))).is_err());
    }

    #[test]
    fn routes_by_server() {
        let sid: u64 = 7 << 22;
        let s3 = Shard { id: 1, count: 3 };
        assert!(s3.wants(&Target::Server(sid)));
        assert!(!Shard { id: 0, count: 3 }.wants(&Target::Server(sid)));
        assert!(!s3.wants(&Target::Users(vec![1])));
        assert!(Shard { id: 0, count: 3 }.wants(&Target::Users(vec![1])));
        let mut ready = json!({ "servers": [{ "id": sid.to_string() }, { "id": (6u64 << 22).to_string() }], "dms": [1] });
        s3.filter_ready(&mut ready);
        assert_eq!(ready["servers"].as_array().unwrap().len(), 1);
        assert_eq!(ready["dms"], json!([]));
    }
}
