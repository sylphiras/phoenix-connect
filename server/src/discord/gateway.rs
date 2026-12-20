//! Discord's gateway protocol (`/discord-gateway`), for bots built with Discord libraries.
//!
//! Numeric opcodes (10 Hello, 2 Identify, 1/11 Heartbeat, 0 Dispatch, 3 Presence, 8 Request Guild
//! Members, 6 Resume → 9 Invalid Session), intents, sharding, and Discord's event names and shapes,
//! on top of the same event stream the Phoenix app uses. Only JSON encoding; compression is not used
//! (libraries handle plain text frames).

use super::shape;
use crate::auth::{bot_for_token, AuthUser};
use crate::gateway::{self as phx, Event};
use crate::routes::apps;
use crate::state::AppState;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::sync::broadcast;

pub mod intents {
    pub const GUILDS: u64 = 1 << 0;
    pub const GUILD_MEMBERS: u64 = 1 << 1;
    pub const GUILD_EXPRESSIONS: u64 = 1 << 3;
    pub const GUILD_WEBHOOKS: u64 = 1 << 5;
    pub const GUILD_VOICE_STATES: u64 = 1 << 7;
    pub const GUILD_PRESENCES: u64 = 1 << 8;
    pub const GUILD_MESSAGES: u64 = 1 << 9;
    pub const GUILD_MESSAGE_REACTIONS: u64 = 1 << 10;
    pub const GUILD_MESSAGE_TYPING: u64 = 1 << 11;
    pub const DIRECT_MESSAGES: u64 = 1 << 12;
    pub const DIRECT_MESSAGE_REACTIONS: u64 = 1 << 13;
    pub const DIRECT_MESSAGE_TYPING: u64 = 1 << 14;
    pub const MESSAGE_CONTENT: u64 = 1 << 15;
    pub const GUILD_SCHEDULED_EVENTS: u64 = 1 << 16;
    pub const ALL: u64 = (1 << 26) - 1;
}

/// Discord events this gateway sends.
pub const SUPPORTED_EVENTS: &[&str] = &[
    "READY", "RESUMED", "GUILD_CREATE", "GUILD_UPDATE", "GUILD_DELETE",
    "GUILD_ROLE_CREATE", "GUILD_ROLE_UPDATE", "GUILD_ROLE_DELETE",
    "CHANNEL_CREATE", "CHANNEL_UPDATE", "CHANNEL_DELETE", "CHANNEL_PINS_UPDATE",
    "THREAD_CREATE", "THREAD_UPDATE", "THREAD_DELETE", "THREAD_MEMBERS_UPDATE",
    "GUILD_MEMBER_ADD", "GUILD_MEMBER_UPDATE", "GUILD_MEMBER_REMOVE", "GUILD_MEMBERS_CHUNK",
    "GUILD_EMOJIS_UPDATE", "GUILD_STICKERS_UPDATE",
    "MESSAGE_CREATE", "MESSAGE_UPDATE", "MESSAGE_DELETE", "MESSAGE_DELETE_BULK",
    "MESSAGE_REACTION_ADD", "MESSAGE_REACTION_REMOVE", "TYPING_START", "PRESENCE_UPDATE",
    "VOICE_STATE_UPDATE", "WEBHOOKS_UPDATE", "INTERACTION_CREATE", "USER_UPDATE",
    "GUILD_SCHEDULED_EVENT_CREATE", "GUILD_SCHEDULED_EVENT_UPDATE", "GUILD_SCHEDULED_EVENT_DELETE",
    "GUILD_SCHEDULED_EVENT_USER_ADD", "GUILD_SCHEDULED_EVENT_USER_REMOVE",
];

pub async fn handler(
    ws: WebSocketUpgrade,
    Query(q): Query<HashMap<String, String>>,
    State(state): State<AppState>,
) -> Response {
    let version: u8 = q.get("v").and_then(|v| v.parse().ok()).unwrap_or(10);
    let etf = q.get("encoding").map(|e| e == "etf").unwrap_or(false);
    ws.on_upgrade(move |socket| run(socket, state, version, etf))
}

fn op(code: u8, d: Value) -> WsMessage {
    WsMessage::Text(json!({ "op": code, "d": d, "s": null, "t": null }).to_string().into())
}

fn dispatch(t: &str, seq: u64, d: &Value) -> WsMessage {
    WsMessage::Text(json!({ "op": 0, "t": t, "s": seq, "d": d }).to_string().into())
}

fn close(code: u16, reason: &str) -> WsMessage {
    WsMessage::Close(Some(CloseFrame { code, reason: reason.to_owned().into() }))
}

struct Session {
    user: AuthUser,
    intents: u64,
    shard: (u64, u64),
}

impl Session {
    fn in_shard(&self, guild_id: u64) -> bool {
        self.shard.1 <= 1 || (guild_id >> 22) % self.shard.1 == self.shard.0
    }
}

async fn identify(state: &AppState, d: &Value) -> Result<Session, (u16, &'static str)> {
    let token = d["token"].as_str().unwrap_or_default().trim();
    let token = token.strip_prefix("Bot ").unwrap_or(token).trim();
    let user = bot_for_token(state, token).await.map_err(|_| (4004, "Authentication failed."))?;
    let intents = d["intents"].as_u64().unwrap_or(0);
    if intents & !intents::ALL != 0 {
        return Err((4013, "Invalid intent(s)."));
    }
    let flags = apps::load_app(state, user.id).await.ok().flatten().map(|a| a.flags).unwrap_or(0);
    let allowed = |flag: u32| flags & flag != 0;
    if (intents & intents::GUILD_MEMBERS != 0 && !allowed(apps::FLAG_MEMBERS))
        || (intents & intents::GUILD_PRESENCES != 0 && !allowed(apps::FLAG_PRESENCE))
        || (intents & intents::MESSAGE_CONTENT != 0 && !allowed(apps::FLAG_MESSAGE_CONTENT))
    {
        return Err((4014, "Disallowed intent(s). Turn them on in the developer portal (Bot tab)."));
    }
    let shard = d["shard"]
        .as_array()
        .and_then(|a| Some((a.first()?.as_u64()?, a.get(1)?.as_u64()?)))
        .unwrap_or((0, 1));
    if shard.1 == 0 || shard.0 >= shard.1 {
        return Err((4010, "Invalid shard."));
    }
    Ok(Session { user, intents, shard })
}

async fn run(socket: WebSocket, state: AppState, version: u8, etf: bool) {
    let (mut tx, mut rx) = socket.split();
    if etf {
        let _ = tx.send(close(4002, "Phoenix only speaks JSON. Use encoding=json.")).await;
        return;
    }
    if !(6..=10).contains(&version) {
        let _ = tx.send(close(4012, "Invalid API version.")).await;
        return;
    }
    if tx.send(op(10, json!({ "heartbeat_interval": phx::HEARTBEAT_MS }))).await.is_err() {
        return;
    }

    // Wait for Identify. Heartbeats and Resume attempts may come first.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let session = loop {
        let next = tokio::time::timeout_at(deadline, rx.next()).await;
        let Ok(Some(Ok(WsMessage::Text(text)))) = next else {
            let _ = tx.send(close(4003, "Not authenticated.")).await;
            return;
        };
        let Ok(frame) = serde_json::from_str::<Value>(&text) else {
            let _ = tx.send(close(4002, "Decode error.")).await;
            return;
        };
        match frame["op"].as_u64() {
            Some(1) => {
                let _ = tx.send(op(11, Value::Null)).await;
            }
            // Phoenix doesn't keep sessions to resume: start a new one.
            Some(6) => {
                let _ = tx.send(op(9, json!(false))).await;
            }
            Some(2) => match identify(&state, &frame["d"]).await {
                Ok(s) => break s,
                Err((code, reason)) => {
                    let _ = tx.send(close(code, reason)).await;
                    return;
                }
            },
            _ => {
                let _ = tx.send(close(4003, "Not authenticated.")).await;
                return;
            }
        }
    };
    let me = session.user.id;
    super::record(&state, me, "GATEWAY", "op 2 identify", true);

    let mut events = state.gateway.tx.subscribe();
    let server_ids: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at")
        .bind(me)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let mut servers: HashSet<u64> = server_ids.iter().map(|s| s.0).collect();
    let mine: Vec<u64> = server_ids.iter().map(|s| s.0).filter(|g| session.in_shard(*g)).collect();
    let mut user_json = match crate::models::load_user(&state.db, me).await {
        Ok(Some(u)) => serde_json::to_value(u).unwrap_or(Value::Null),
        _ => return,
    };
    shape::user(&state, &mut user_json);
    user_json["verified"] = json!(true);
    user_json["mfa_enabled"] = json!(false);
    let app = apps::load_app(&state, me).await.ok().flatten();
    let session_id = format!("{:032x}", rand::random::<u128>());
    let ready = json!({
        "v": version,
        "user": user_json,
        "guilds": mine.iter().map(|g| json!({ "id": g.to_string(), "unavailable": true })).collect::<Vec<_>>(),
        "session_id": session_id,
        "session_type": "normal",
        "resume_gateway_url": super::gateway_url(&state),
        "shard": [session.shard.0, session.shard.1],
        "application": { "id": me.to_string(), "flags": app.map(|a| a.flags).unwrap_or(0) },
        "private_channels": [],
        "relationships": [],
        "presences": [],
        "guild_join_requests": [],
        "user_settings": {},
        "geo_ordered_rtc_regions": [],
        "_trace": ["phoenix-connect"],
    });
    let mut seq = 1u64;
    if tx.send(dispatch("READY", seq, &ready)).await.is_err() {
        return;
    }
    // Discord sends GUILD_CREATE for each guild after READY, whatever the intents.
    for g in &mine {
        if let Some(payload) = guild_create(&state, *g, &session).await {
            seq += 1;
            if tx.send(dispatch("GUILD_CREATE", seq, &payload)).await.is_err() {
                return;
            }
        }
    }
    if let Some(status) = state.gateway.connect(me) {
        phx::broadcast_presence(&state, me, &status).await;
    }

    let mut visible_cache: HashMap<u64, bool> = HashMap::new();
    let mut last_beat = tokio::time::Instant::now();
    let mut check = tokio::time::interval(Duration::from_secs(15));
    let content = session.intents & intents::MESSAGE_CONTENT != 0;

    loop {
        tokio::select! {
            msg = rx.next() => {
                let Some(Ok(msg)) = msg else { break };
                let text = match msg {
                    WsMessage::Text(t) => t,
                    WsMessage::Close(_) => break,
                    _ => continue,
                };
                let Ok(frame) = serde_json::from_str::<Value>(&text) else { continue };
                let code = frame["op"].as_u64().unwrap_or(99);
                match code {
                    1 => {
                        last_beat = tokio::time::Instant::now();
                        if tx.send(op(11, Value::Null)).await.is_err() { break; }
                    }
                    3 => {
                        super::record(&state, me, "GATEWAY", "op 3 presence update", true);
                        let status = frame["d"]["status"].as_str().unwrap_or("online");
                        let status = if status == "offline" { "invisible" } else { status };
                        if ["online", "idle", "dnd", "invisible"].contains(&status) {
                            let visible = state.gateway.set_status(me, status, None);
                            phx::broadcast_presence(&state, me, &visible).await;
                        }
                    }
                    8 => {
                        super::record(&state, me, "GATEWAY", "op 8 request guild members", true);
                        for chunk in member_chunks(&state, &frame["d"], &servers).await {
                            seq += 1;
                            if tx.send(dispatch("GUILD_MEMBERS_CHUNK", seq, &chunk)).await.is_err() { break; }
                        }
                    }
                    4 => super::record(&state, me, "GATEWAY", "op 4 voice state update", false),
                    6 => {
                        let _ = tx.send(op(9, json!(false))).await;
                    }
                    2 => {
                        let _ = tx.send(close(4005, "Already authenticated.")).await;
                        break;
                    }
                    n => super::record(&state, me, "GATEWAY", &format!("op {n}"), false),
                }
            }
            ev = events.recv() => {
                let ev = match ev {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                if !phx::wants(&state, &session.user, &servers, &mut visible_cache, &ev).await {
                    continue;
                }
                phx::track_membership(me, &mut servers, &mut visible_cache, &ev);
                if ev.name == "SESSION_INVALIDATE" {
                    let _ = tx.send(close(4004, "Authentication failed.")).await;
                    break;
                }
                for (name, data) in translate(&state, &session, &ev, content).await {
                    seq += 1;
                    if tx.send(dispatch(name, seq, &data)).await.is_err() { break; }
                }
            }
            _ = check.tick() => {
                if last_beat.elapsed() > Duration::from_millis(phx::HEARTBEAT_MS * 2) {
                    let _ = tx.send(close(4009, "Session timed out.")).await;
                    break;
                }
            }
        }
    }

    if state.gateway.disconnect(me) {
        phx::broadcast_presence(&state, me, "offline").await;
    }
}

async fn guild_create(state: &AppState, guild_id: u64, session: &Session) -> Option<Value> {
    let mut v = phx::server_payload(state, guild_id, session.user.id).await.ok().flatten()?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE server_id = ?")
        .bind(guild_id)
        .fetch_one(&state.db)
        .await
        .ok()?;
    let presences = if session.intents & intents::GUILD_PRESENCES != 0 {
        let ids: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM members WHERE server_id = ? LIMIT 1000")
            .bind(guild_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
        ids.into_iter()
            .filter_map(|(uid,)| {
                let status = state.gateway.status_of(uid);
                (status != "offline").then(|| presence(uid, Some(guild_id), &status))
            })
            .collect()
    } else {
        vec![]
    };
    shape::guild_create(state, &mut v, count, presences);
    Some(v)
}

fn presence(user_id: u64, guild_id: Option<u64>, status: &str) -> Value {
    json!({
        "user": { "id": user_id.to_string() },
        "guild_id": guild_id.map(|g| g.to_string()),
        "status": status,
        "activities": [],
        "client_status": if status == "offline" { json!({}) } else { json!({ "web": status }) },
    })
}

/// Answer op 8: GUILD_MEMBERS_CHUNK events of up to 1000 members.
async fn member_chunks(state: &AppState, d: &Value, servers: &HashSet<u64>) -> Vec<Value> {
    // Libraries send ids as strings or numbers.
    let as_id = |v: &Value| match v {
        Value::String(s) => crate::ids::parse(s),
        Value::Number(n) => n.as_u64(),
        _ => None,
    };
    let guilds: Vec<u64> = match &d["guild_id"] {
        Value::Array(a) => a.iter().filter_map(as_id).collect(),
        v => as_id(v).into_iter().collect(),
    };
    let query = d["query"].as_str().map(str::to_lowercase);
    let limit = d["limit"].as_u64().filter(|l| *l > 0).unwrap_or(100_000);
    let user_ids: Option<Vec<u64>> = match &d["user_ids"] {
        Value::Array(a) => Some(a.iter().filter_map(as_id).collect()),
        Value::Null => None,
        v => Some(as_id(v).into_iter().collect()),
    };
    let nonce = d.get("nonce").cloned();
    let mut out = Vec::new();
    for g in guilds.into_iter().filter(|g| servers.contains(g)) {
        let ids: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM members WHERE server_id = ? ORDER BY user_id")
            .bind(g)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
        let mut members = Vec::new();
        let mut not_found = Vec::new();
        if let Some(wanted) = &user_ids {
            for u in wanted {
                if !ids.iter().any(|i| i.0 == *u) {
                    not_found.push(json!(u.to_string()));
                }
            }
        }
        for (uid,) in ids {
            if members.len() as u64 >= limit {
                break;
            }
            if let Some(w) = &user_ids {
                if !w.contains(&uid) {
                    continue;
                }
            }
            let Ok(Some(m)) = crate::models::load_member(&state.db, g, uid).await else { continue };
            if let Some(q) = query.as_deref().filter(|q| !q.is_empty()) {
                let hit = m.user.username.to_lowercase().starts_with(q)
                    || m.nickname.as_deref().is_some_and(|n| n.to_lowercase().starts_with(q))
                    || m.user.display_name.as_deref().is_some_and(|n| n.to_lowercase().starts_with(q));
                if !hit {
                    continue;
                }
            }
            let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
            shape::member(state, &mut v);
            if let Some(map) = v.as_object_mut() {
                map.remove("guild_id");
            }
            members.push(v);
        }
        let chunks: Vec<Vec<Value>> = if members.is_empty() {
            vec![vec![]]
        } else {
            members.chunks(1000).map(<[Value]>::to_vec).collect()
        };
        let count = chunks.len();
        for (i, c) in chunks.into_iter().enumerate() {
            let mut chunk = json!({
                "guild_id": g.to_string(),
                "members": c,
                "chunk_index": i,
                "chunk_count": count,
            });
            if i == 0 && !not_found.is_empty() {
                chunk["not_found"] = json!(not_found);
            }
            if d["presences"].as_bool() == Some(true) {
                chunk["presences"] = json!(chunk["members"]
                    .as_array()
                    .map(|ms| ms
                        .iter()
                        .filter_map(|m| {
                            let uid = m["user"]["id"].as_str()?.parse::<u64>().ok()?;
                            let s = state.gateway.status_of(uid);
                            (s != "offline").then(|| presence(uid, Some(g), &s))
                        })
                        .collect::<Vec<_>>())
                    .unwrap_or_default());
            }
            if let Some(n) = &nonce {
                chunk["nonce"] = n.clone();
            }
            out.push(chunk);
        }
    }
    out
}

fn guild_of(v: &Value) -> Option<u64> {
    v.get("server_id")
        .or_else(|| v.get("guild_id"))
        .and_then(Value::as_str)
        .and_then(crate::ids::parse)
}

/// Phoenix event → Discord events (usually one; none if the bot didn't ask for it).
async fn translate(state: &AppState, s: &Session, ev: &Event, content: bool) -> Vec<(&'static str, Value)> {
    let i = s.intents;
    let has = |bit: u64| i & bit != 0;
    let mut d = ev.data.clone();
    let guild = guild_of(&d);
    if let Some(g) = guild {
        if !s.in_shard(g) {
            return vec![];
        }
    } else if s.shard.0 != 0 && !matches!(&*ev.name, "SERVER_CREATE" | "SERVER_UPDATE" | "SERVER_DELETE") {
        // DMs and other events with no guild go to shard 0, like Discord.
        return vec![];
    }
    let guild_or_dm = |g: u64, dm: u64| if guild.is_some() { has(g) } else { has(dm) };
    let one = |name: &'static str, d: Value| vec![(name, d)];
    match &*ev.name {
        "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
            if !guild_or_dm(intents::GUILD_MESSAGES, intents::DIRECT_MESSAGES) {
                return vec![];
            }
            if !content {
                apps::redact_for_bot(&mut d, s.user.id);
            }
            shape::message(state, &mut d).await;
            one(if ev.name == "MESSAGE_CREATE" { "MESSAGE_CREATE" } else { "MESSAGE_UPDATE" }, d)
        }
        "MESSAGE_DELETE" | "MESSAGE_DELETE_BULK" => {
            if !guild_or_dm(intents::GUILD_MESSAGES, intents::DIRECT_MESSAGES) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one(if ev.name == "MESSAGE_DELETE" { "MESSAGE_DELETE" } else { "MESSAGE_DELETE_BULK" }, d)
        }
        "REACTION_ADD" | "REACTION_REMOVE" => {
            if !guild_or_dm(intents::GUILD_MESSAGE_REACTIONS, intents::DIRECT_MESSAGE_REACTIONS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            let e = d["emoji"].as_str().unwrap_or_default().to_owned();
            d["emoji"] = shape::reaction_emoji(&e);
            d["burst"] = json!(false);
            d["type"] = json!(0);
            if ev.name == "REACTION_ADD" {
                if let (Some(g), Some(u)) = (guild, d["user_id"].as_str().and_then(crate::ids::parse)) {
                    if let Ok(Some(m)) = crate::models::load_member(&state.db, g, u).await {
                        let mut mv = serde_json::to_value(m).unwrap_or(Value::Null);
                        shape::member(state, &mut mv);
                        d["member"] = mv;
                    }
                }
            }
            one(if ev.name == "REACTION_ADD" { "MESSAGE_REACTION_ADD" } else { "MESSAGE_REACTION_REMOVE" }, d)
        }
        "TYPING_START" => {
            if !guild_or_dm(intents::GUILD_MESSAGE_TYPING, intents::DIRECT_MESSAGE_TYPING) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            if let Some(m) = d.as_object_mut() {
                m.remove("username");
            }
            one("TYPING_START", d)
        }
        "SERVER_CREATE" => {
            let Some(g) = d["id"].as_str().and_then(crate::ids::parse) else { return vec![] };
            if !s.in_shard(g) {
                return vec![];
            }
            match guild_create(state, g, s).await {
                Some(v) => one("GUILD_CREATE", v),
                None => vec![],
            }
        }
        "SERVER_UPDATE" => {
            if !has(intents::GUILDS) {
                return vec![];
            }
            shape::guild_rest(state, &mut d).await;
            one("GUILD_UPDATE", d)
        }
        "SERVER_DELETE" => one("GUILD_DELETE", json!({ "id": d["id"] })),
        "ROLE_CREATE" | "ROLE_UPDATE" => {
            if !has(intents::GUILDS) {
                return vec![];
            }
            let gid = d["server_id"].clone();
            shape::role(&mut d);
            one(if ev.name == "ROLE_CREATE" { "GUILD_ROLE_CREATE" } else { "GUILD_ROLE_UPDATE" }, json!({ "guild_id": gid, "role": d }))
        }
        "ROLE_DELETE" => {
            if !has(intents::GUILDS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one("GUILD_ROLE_DELETE", d)
        }
        "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "CHANNEL_DELETE" | "THREAD_CREATE" | "THREAD_UPDATE" | "THREAD_DELETE" => {
            if guild.is_some() && !has(intents::GUILDS) {
                return vec![];
            }
            shape::channel(state, &mut d);
            let name = match &*ev.name {
                "CHANNEL_CREATE" => "CHANNEL_CREATE",
                "CHANNEL_UPDATE" => "CHANNEL_UPDATE",
                "CHANNEL_DELETE" => "CHANNEL_DELETE",
                "THREAD_CREATE" => "THREAD_CREATE",
                "THREAD_UPDATE" => "THREAD_UPDATE",
                _ => "THREAD_DELETE",
            };
            one(name, d)
        }
        "THREAD_MEMBERS_UPDATE" => {
            if !has(intents::GUILDS) && !has(intents::GUILD_MEMBERS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one("THREAD_MEMBERS_UPDATE", d)
        }
        "CHANNEL_PINS_UPDATE" => {
            if !guild_or_dm(intents::GUILDS, intents::DIRECT_MESSAGES) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one("CHANNEL_PINS_UPDATE", d)
        }
        "MEMBER_ADD" | "MEMBER_UPDATE" => {
            // Discord always tells a bot about changes to its own member.
            let own = d["user"]["id"].as_str() == Some(&s.user.id.to_string());
            if !has(intents::GUILD_MEMBERS) && !(own && ev.name == "MEMBER_UPDATE") {
                return vec![];
            }
            shape::member(state, &mut d);
            one(if ev.name == "MEMBER_ADD" { "GUILD_MEMBER_ADD" } else { "GUILD_MEMBER_UPDATE" }, d)
        }
        "MEMBER_REMOVE" => {
            if !has(intents::GUILD_MEMBERS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            if let Some(u) = d.get_mut("user") {
                shape::user(state, u);
            }
            one("GUILD_MEMBER_REMOVE", d)
        }
        "SERVER_EMOJIS_UPDATE" => {
            if !has(intents::GUILD_EXPRESSIONS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            if let Some(Value::Array(es)) = d.get_mut("emojis") {
                for e in es {
                    shape::emoji(state, e);
                }
            }
            one("GUILD_EMOJIS_UPDATE", d)
        }
        "SERVER_STICKERS_UPDATE" => {
            if !has(intents::GUILD_EXPRESSIONS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            if let Some(Value::Array(ss)) = d.get_mut("stickers") {
                for st in ss {
                    shape::sticker(state, st);
                }
            }
            one("GUILD_STICKERS_UPDATE", d)
        }
        "WEBHOOKS_UPDATE" => {
            if !has(intents::GUILD_WEBHOOKS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one("WEBHOOKS_UPDATE", d)
        }
        "VOICE_STATE_UPDATE" => {
            if !has(intents::GUILD_VOICE_STATES) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            one("VOICE_STATE_UPDATE", d)
        }
        "PRESENCE_UPDATE" => {
            if !has(intents::GUILD_PRESENCES) {
                return vec![];
            }
            let Some(uid) = d["user_id"].as_str().and_then(crate::ids::parse) else { return vec![] };
            let status = d["status"].as_str().unwrap_or("offline").to_owned();
            let shared: Vec<(u64,)> = sqlx::query_as(
                "SELECT a.server_id FROM members a JOIN members b ON b.server_id = a.server_id WHERE a.user_id = ? AND b.user_id = ?",
            )
            .bind(uid)
            .bind(s.user.id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
            shared
                .into_iter()
                .filter(|(g,)| s.in_shard(*g))
                .map(|(g,)| ("PRESENCE_UPDATE", presence(uid, Some(g), &status)))
                .collect()
        }
        "INTERACTION_CREATE" => {
            interaction(state, &mut d).await;
            one("INTERACTION_CREATE", d)
        }
        "USER_UPDATE" => {
            if d["id"].as_str() != Some(&s.user.id.to_string()) {
                return vec![];
            }
            shape::user(state, &mut d);
            one("USER_UPDATE", d)
        }
        "SCHEDULED_EVENT_CREATE" | "SCHEDULED_EVENT_UPDATE" | "SCHEDULED_EVENT_DELETE" | "SCHEDULED_EVENT_USER_ADD" | "SCHEDULED_EVENT_USER_REMOVE" => {
            if !has(intents::GUILD_SCHEDULED_EVENTS) {
                return vec![];
            }
            shape::rename_server_ids(&mut d);
            let name = match &*ev.name {
                "SCHEDULED_EVENT_CREATE" => "GUILD_SCHEDULED_EVENT_CREATE",
                "SCHEDULED_EVENT_UPDATE" => "GUILD_SCHEDULED_EVENT_UPDATE",
                "SCHEDULED_EVENT_DELETE" => "GUILD_SCHEDULED_EVENT_DELETE",
                "SCHEDULED_EVENT_USER_ADD" => "GUILD_SCHEDULED_EVENT_USER_ADD",
                _ => "GUILD_SCHEDULED_EVENT_USER_REMOVE",
            };
            one(name, d)
        }
        // Phoenix-only events (read states, friends, settings, captions, ...) aren't sent.
        _ => vec![],
    }
}

/// Interactions are already in Discord's format; users, members, and messages inside get the
/// same touch-ups as everywhere else.
async fn interaction(state: &AppState, d: &mut Value) {
    if let Some(m) = d.get_mut("member") {
        shape::member(state, m);
        if let Some(map) = m.as_object_mut() {
            map.remove("guild_id");
        }
    }
    if let Some(u) = d.get_mut("user") {
        shape::user(state, u);
    }
    if let Some(c) = d.get_mut("channel") {
        shape::channel(state, c);
    }
    if d.get("message").is_some_and(Value::is_object) {
        let mut m = d["message"].take();
        shape::message(state, &mut m).await;
        d["message"] = m;
    }
    let resolved = &mut d["data"]["resolved"];
    if let Some(Value::Object(us)) = resolved.get_mut("users") {
        for u in us.values_mut() {
            shape::user(state, u);
        }
    }
    if let Some(Value::Object(ms)) = resolved.get_mut("members") {
        for m in ms.values_mut() {
            shape::member(state, m);
            if let Some(map) = m.as_object_mut() {
                map.remove("guild_id");
                map.remove("user");
            }
        }
    }
    if let Some(Value::Object(rs)) = resolved.get_mut("roles") {
        rs.values_mut().for_each(shape::role);
    }
    if let Some(Value::Object(cs)) = resolved.get_mut("channels") {
        for c in cs.values_mut() {
            shape::channel(state, c);
        }
    }
    if d["data"]["resolved"].get("messages").is_some() {
        let mut msgs = d["data"]["resolved"]["messages"].take();
        if let Value::Object(ms) = &mut msgs {
            for m in ms.values_mut() {
                shape::message(state, m).await;
            }
        }
        d["data"]["resolved"]["messages"] = msgs;
    }
    if d["data"]["resolved"].is_null() {
        if let Some(data) = d["data"].as_object_mut() {
            data.remove("resolved");
        }
    }
    shape::rename_server_ids(d);
}
