//! Running several Phoenix nodes behind a load balancer.
//!
//! Every node runs the full API and gateway. They talk over one Valkey (or Redis) pub/sub channel:
//!
//! - **Events**: anything a node dispatches is published, and every other node hands it to its own
//!   gateway connections, so it doesn't matter which node someone is connected to.
//! - **Presence**: each node says who connects, disconnects or changes status, and sends a full
//!   snapshot with its heartbeat every few seconds so a missed message heals itself.
//! - **Voice states**: every change is published; a node that starts asks the others for theirs.
//! - **Leader**: one node holds a Valkey lock and runs the once-per-cluster jobs (upload cleanup,
//!   event reminders, auto-archive) and cleans up after nodes that stop.
//!
//! With no `[cluster] valkey_url` none of this runs and the node works alone, as before.

use crate::gateway::{Event, NODE_TIMEOUT};
use crate::state::AppState;
use crate::voice::VoiceState;
use anyhow::Context;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const CHANNEL: &str = "phoenix:bus";
const LEADER_KEY: &str = "phoenix:leader";
const NODE_SEQ_KEY: &str = "phoenix:node_seq";
const HEARTBEAT: Duration = Duration::from_secs(10);
const LEADER_TTL_MS: u64 = 30_000;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum BusMsg {
    Event(Arc<Event>),
    Presence {
        user_id: u64,
        /// None: no connections left on that node.
        status: Option<String>,
        #[serde(default)]
        activities: Vec<serde_json::Value>,
    },
    ServerActivity {
        user_id: u64,
        source: String,
        activity: Option<serde_json::Value>,
    },
    Voice {
        user_id: u64,
        state: Option<VoiceState>,
    },
    Heartbeat {
        presence: Vec<(u64, crate::gateway::RemotePresence)>,
    },
    /// A node just started and wants everyone's voice states.
    Hello,
    VoiceSnapshot {
        states: Vec<(u64, VoiceState)>,
        #[serde(default)]
        activities: Vec<(u64, String, serde_json::Value)>,
    },
}

#[derive(Serialize)]
struct OutEnvelope<'a> {
    node: u16,
    msg: &'a BusMsg,
}

#[derive(Deserialize)]
struct InEnvelope {
    node: u16,
    msg: BusMsg,
}

/// Pick this node's id: the configured one, or the next free number from Valkey.
pub async fn node_id(cfg: &crate::config::Config) -> anyhow::Result<u16> {
    if let Some(id) = cfg.cluster.node_id {
        anyhow::ensure!(id < 1024, "[cluster] node_id must be between 0 and 1023");
        return Ok(id);
    }
    if cfg.cluster.valkey_url.is_empty() {
        return Ok((std::process::id() & 0x3ff) as u16);
    }
    let client = redis::Client::open(cfg.cluster.valkey_url.as_str())?;
    let mut conn = client
        .get_multiplexed_async_connection()
        .await
        .context("Can't reach Valkey. Check [cluster] valkey_url")?;
    let n: u64 = redis::cmd("INCR")
        .arg(NODE_SEQ_KEY)
        .query_async(&mut conn)
        .await?;
    Ok((n % 1024) as u16)
}

/// Connect this node to the others. Does nothing when no Valkey URL is set.
pub async fn start(state: &AppState) -> anyhow::Result<()> {
    let url = state.cfg.cluster.valkey_url.clone();
    if url.is_empty() {
        return Ok(());
    }
    let node = state.ids.worker() as u16;
    let client = redis::Client::open(url.as_str())?;
    let publisher = client
        .get_connection_manager()
        .await
        .context("Can't reach Valkey. Check [cluster] valkey_url")?;

    let (tx, rx) = mpsc::unbounded_channel();
    state.gateway.attach_bus(node, tx);
    state.gateway.set_leader(false);
    tokio::spawn(publish_loop(node, publisher.clone(), rx));
    tokio::spawn(subscribe_loop(client, state.clone()));
    tokio::spawn(housekeeping_loop(state.clone(), publisher));
    tracing::info!("cluster: node {node} joined through Valkey");
    Ok(())
}

async fn publish_loop(
    node: u16,
    mut conn: redis::aio::ConnectionManager,
    mut rx: mpsc::UnboundedReceiver<BusMsg>,
) {
    while let Some(msg) = rx.recv().await {
        let Ok(text) = serde_json::to_string(&OutEnvelope { node, msg: &msg }) else {
            continue;
        };
        let res: redis::RedisResult<()> = redis::cmd("PUBLISH")
            .arg(CHANNEL)
            .arg(text)
            .query_async(&mut conn)
            .await;
        if let Err(e) = res {
            tracing::warn!("cluster: publish failed: {e}");
        }
    }
}

async fn subscribe_loop(client: redis::Client, state: AppState) {
    let me = state.gateway.node_id();
    loop {
        match client.get_async_pubsub().await {
            Ok(mut ps) => {
                if let Err(e) = ps.subscribe(CHANNEL).await {
                    tracing::warn!("cluster: subscribe failed: {e}");
                } else {
                    // Ask for voice states we may have missed (at start, or after a reconnect).
                    state.gateway.publish_hello();
                    let mut stream = ps.on_message();
                    while let Some(m) = stream.next().await {
                        let Ok(text) = m.get_payload::<String>() else {
                            continue;
                        };
                        match serde_json::from_str::<InEnvelope>(&text) {
                            Ok(env) if env.node != me => handle(&state, env.node, env.msg),
                            Ok(_) => {}
                            Err(e) => tracing::warn!("cluster: bad bus message: {e}"),
                        }
                    }
                }
            }
            Err(e) => tracing::warn!("cluster: can't reach Valkey: {e}"),
        }
        tracing::warn!("cluster: lost the Valkey subscription; retrying");
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn handle(state: &AppState, node: u16, msg: BusMsg) {
    let gw = &state.gateway;
    match msg {
        BusMsg::Event(ev) => {
            gw.remote_heartbeat(node, None);
            let ev = Arc::try_unwrap(ev).unwrap_or_else(|a| Event {
                target: a.target.clone(),
                name: a.name.clone(),
                data: a.data.clone(),
            });
            gw.deliver_remote(ev);
        }
        BusMsg::Presence {
            user_id,
            status,
            activities,
        } => {
            if gw.remote_presence(node, user_id, status, activities) {
                let state = state.clone();
                tokio::spawn(async move {
                    crate::gateway::broadcast_presence(&state, user_id, "offline").await;
                });
            }
        }
        BusMsg::Voice { user_id, state } => {
            gw.remote_heartbeat(node, None);
            gw.remote_voice(user_id, state);
        }
        BusMsg::Heartbeat { presence } => gw.remote_heartbeat(node, Some(presence)),
        BusMsg::Hello => {
            gw.remote_heartbeat(node, None);
            gw.publish_voice_snapshot();
        }
        BusMsg::VoiceSnapshot { states, activities } => {
            for (uid, vs) in states {
                if gw.voice_state(uid).is_none() {
                    gw.remote_voice(uid, Some(vs));
                }
            }
            for (uid, source, a) in activities {
                gw.apply_server_activity(uid, &source, Some(a));
            }
        }
        BusMsg::ServerActivity {
            user_id,
            source,
            activity,
        } => {
            gw.apply_server_activity(user_id, &source, activity);
        }
    }
}

/// Heartbeats, leader election, and cleaning up after nodes that went away.
async fn housekeeping_loop(state: AppState, mut conn: redis::aio::ConnectionManager) {
    let node = state.gateway.node_id().to_string();
    let started = Instant::now();
    let renew = redis::Script::new(
        r"if redis.call('GET', KEYS[1]) == ARGV[1] then
              return redis.call('PEXPIRE', KEYS[1], ARGV[2])
          end
          return 0",
    );
    let mut tick = tokio::time::interval(HEARTBEAT);
    loop {
        tick.tick().await;
        state.gateway.publish_heartbeat();

        // Leader: renew our lock, or take it if nobody holds it.
        let leader = if state.gateway.is_leader() {
            renew
                .key(LEADER_KEY)
                .arg(&node)
                .arg(LEADER_TTL_MS)
                .invoke_async::<i64>(&mut conn)
                .await
                .map(|n| n == 1)
        } else {
            redis::cmd("SET")
                .arg(LEADER_KEY)
                .arg(&node)
                .arg("NX")
                .arg("PX")
                .arg(LEADER_TTL_MS)
                .query_async::<Option<String>>(&mut conn)
                .await
                .map(|r| r.is_some())
        };
        match leader {
            Ok(v) => state.gateway.set_leader(v),
            Err(e) => {
                tracing::warn!("cluster: leader check failed: {e}");
                state.gateway.set_leader(false);
            }
        }

        let gone = state.gateway.prune_nodes();
        // Give a new node time to hear from everyone before it cleans up after anyone.
        if !state.gateway.is_leader() || started.elapsed() < NODE_TIMEOUT {
            continue;
        }
        for uid in gone {
            crate::gateway::broadcast_presence(&state, uid, "offline").await;
        }
        reap_voice(&state).await;
    }
}

/// Take people out of voice channels when they have no connection on any node.
pub async fn reap_voice(state: &AppState) {
    for vs in state.gateway.all_voice_states() {
        let Ok(uid) = vs.user_id.parse::<u64>() else {
            continue;
        };
        if state.gateway.is_connected(uid) {
            continue;
        }
        let _ = crate::voice::update_state(
            state,
            uid,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::{Gateway, Target};
    use serde_json::json;

    #[test]
    fn bus_messages_round_trip() {
        let ev = Arc::new(Event {
            target: Target::ServerChannel {
                server_id: 1,
                channel_id: 2,
            },
            name: "MESSAGE_CREATE".into(),
            data: json!({ "content": "hi" }),
        });
        let text = serde_json::to_string(&OutEnvelope {
            node: 3,
            msg: &BusMsg::Event(ev),
        })
        .unwrap();
        let back: InEnvelope = serde_json::from_str(&text).unwrap();
        assert_eq!(back.node, 3);
        let BusMsg::Event(ev) = back.msg else {
            panic!("wrong kind")
        };
        assert_eq!(ev.name, "MESSAGE_CREATE");
        assert_eq!(ev.data["content"], "hi");
    }

    #[test]
    fn presence_spans_nodes() {
        let gw = Gateway::new();
        // Someone is connected on node 7 with Do Not Disturb.
        assert!(!gw.remote_presence(7, 42, Some("dnd".into()), vec![json!({ "name": "Chess" })]));
        assert_eq!(gw.activities_of(42)[0]["name"], "Chess");
        assert!(gw.is_connected(42));
        assert_eq!(gw.status_of(42), "dnd");
        assert_eq!(gw.online_count(), 1);
        // Invisible on another node still reads as offline.
        gw.remote_presence(7, 43, Some("invisible".into()), vec![json!({ "name": "Hidden" })]);
        assert!(gw.activities_of(43).is_empty());
        assert_eq!(gw.status_of(43), "offline");
        assert!(gw.is_connected(43));
        // A snapshot replaces what we knew about that node.
        gw.remote_heartbeat(
            7,
            Some(vec![(
                44,
                crate::gateway::RemotePresence {
                    status: "idle".into(),
                    activities: vec![],
                },
            )]),
        );
        assert!(!gw.is_connected(42));
        assert_eq!(gw.status_of(44), "idle");
        assert!(!gw.remote_presence(7, 44, None, vec![]));
        assert_eq!(gw.status_of(44), "offline");
    }
}
