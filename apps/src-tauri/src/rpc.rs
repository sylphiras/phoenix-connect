//! Local rich presence server: games on this computer tell Phoenix what you're doing ("Ranked,
//! 3 of 5 in party, 12:03 elapsed").
//!
//! It speaks Discord's IPC protocol (the one the Discord Game SDK and the many "discord-rpc"
//! libraries use), on a pipe named `phoenix-ipc-0` instead of `discord-ipc-0`:
//!
//! - Windows: `\\.\pipe\phoenix-ipc-0`
//! - macOS and Linux: `$XDG_RUNTIME_DIR` (or `$TMPDIR`, or `/tmp`) `/phoenix-ipc-0`
//!
//! A game or tool that lets you change the pipe name works as is. With
//! `"rpc_discord_compat": true` in the app's settings.json, Phoenix also answers on
//! `discord-ipc-N` when Discord itself isn't running, so unmodified games show up too.
//!
//! Frames are `op: u32 LE, length: u32 LE, JSON`. Supported: HANDSHAKE (0), FRAME (1) with
//! `SET_ACTIVITY`, CLOSE (2), PING (3) / PONG (4).

use crate::settings;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;
const MAX_FRAME: u32 = 64 * 1024;

static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

pub fn start(app: &AppHandle) {
    let compat = settings::load(app).rpc_discord_compat;
    let app1 = app.clone();
    tauri::async_runtime::spawn(async move {
        serve(app1, "phoenix-ipc").await;
    });
    if compat {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            serve(app2, "discord-ipc").await;
        });
    }
}

async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> std::io::Result<(u32, Value)> {
    let op = r.read_u32_le().await?;
    let len = r.read_u32_le().await?;
    if len > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "frame too big",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf).await?;
    let v = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    Ok((op, v))
}

async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, op: u32, v: &Value) -> std::io::Result<()> {
    let body = v.to_string();
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body.as_bytes());
    w.write_all(&out).await?;
    w.flush().await
}

/// Discord's SDKs send times in seconds; Phoenix uses milliseconds.
pub fn normalize_activity(mut a: Value) -> Value {
    if let Some(ts) = a.get_mut("timestamps").and_then(Value::as_object_mut) {
        for k in ["start", "end"] {
            if let Some(n) = ts.get(k).and_then(Value::as_u64) {
                if n < 100_000_000_000 {
                    ts.insert(k.into(), json!(n * 1000));
                }
            }
        }
    }
    // Things only Discord understands.
    if let Some(o) = a.as_object_mut() {
        o.remove("secrets");
        o.remove("instance");
        o.remove("flags");
    }
    a
}

/// A SET_ACTIVITY: the game's process id and its new activity (None clears it).
pub type ActivityChange = (Option<u32>, Option<Value>);

/// Answer one FRAME. Returns the reply and, for SET_ACTIVITY, the change.
pub fn handle_command(v: &Value) -> (Value, Option<ActivityChange>) {
    let cmd = v["cmd"].as_str().unwrap_or_default();
    let nonce = v["nonce"].clone();
    match cmd {
        "SET_ACTIVITY" => {
            let pid = v["args"]["pid"].as_u64().map(|p| p as u32);
            let activity = v["args"]
                .get("activity")
                .filter(|a| a.is_object())
                .cloned()
                .map(normalize_activity);
            (
                json!({ "cmd": cmd, "data": activity.clone().unwrap_or(Value::Null), "evt": null, "nonce": nonce }),
                Some((pid, activity)),
            )
        }
        "SUBSCRIBE" | "UNSUBSCRIBE" => (
            json!({ "cmd": cmd, "data": { "evt": v["evt"] }, "evt": null, "nonce": nonce }),
            None,
        ),
        _ => (
            json!({ "cmd": cmd, "evt": "ERROR", "data": { "code": 4000, "message": "Phoenix doesn't support that command." }, "nonce": nonce }),
            None,
        ),
    }
}

fn ready() -> Value {
    json!({
        "cmd": "DISPATCH",
        "evt": "READY",
        "nonce": null,
        "data": {
            "v": 1,
            "config": { "cdn_host": "", "api_endpoint": "", "environment": "production" },
            "user": { "id": "0", "username": "phoenix", "discriminator": "0", "global_name": "Phoenix Connect", "avatar": null, "bot": false, "flags": 0, "premium_type": 0 }
        }
    })
}

async fn handle_client<S: AsyncRead + AsyncWrite + Unpin>(app: AppHandle, mut s: S) {
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let mut shaken = false;
    loop {
        let Ok((op, v)) = read_frame(&mut s).await else {
            break;
        };
        match op {
            OP_HANDSHAKE => {
                shaken = true;
                if write_frame(&mut s, OP_FRAME, &ready()).await.is_err() {
                    break;
                }
            }
            OP_FRAME if shaken => {
                let (reply, change) = handle_command(&v);
                if let Some((pid, activity)) = change {
                    app.state::<crate::AppState>()
                        .games
                        .set_rpc(&app, conn, pid, activity);
                }
                if write_frame(&mut s, OP_FRAME, &reply).await.is_err() {
                    break;
                }
            }
            OP_PING => {
                if write_frame(&mut s, OP_PONG, &v).await.is_err() {
                    break;
                }
            }
            OP_CLOSE => break,
            _ => break,
        }
    }
    // The game closed: its activity goes away.
    app.state::<crate::AppState>()
        .games
        .set_rpc(&app, conn, None, None);
}

#[cfg(unix)]
async fn serve(app: AppHandle, base: &str) {
    use tokio::net::{UnixListener, UnixStream};
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".into());
    for i in 0..10 {
        let path = std::path::Path::new(&dir).join(format!("{base}-{i}"));
        if path.exists() {
            // Someone (Discord, or another Phoenix) is already there.
            if UnixStream::connect(&path).await.is_ok() {
                if base == "discord-ipc" {
                    return;
                }
                continue;
            }
            let _ = std::fs::remove_file(&path);
        }
        let Ok(listener) = UnixListener::bind(&path) else {
            continue;
        };
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(handle_client(app, stream));
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(200)).await,
            }
        }
    }
}

#[cfg(windows)]
async fn serve(app: AppHandle, base: &str) {
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
    for i in 0..10 {
        let name = format!(r"\\.\pipe\{base}-{i}");
        if ClientOptions::new().open(&name).is_ok() {
            if base == "discord-ipc" {
                return;
            }
            continue;
        }
        let Ok(mut server) = ServerOptions::new().first_pipe_instance(true).create(&name) else {
            continue;
        };
        loop {
            if server.connect().await.is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                continue;
            }
            let connected = server;
            server = match ServerOptions::new().create(&name) {
                Ok(s) => s,
                Err(_) => return,
            };
            let app = app.clone();
            tauri::async_runtime::spawn(handle_client(app, connected));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_activity() {
        let (reply, change) = handle_command(&json!({
            "cmd": "SET_ACTIVITY", "nonce": "n1",
            "args": { "pid": 42, "activity": { "details": "Ranked", "timestamps": { "start": 1700000000 }, "secrets": { "join": "x" } } }
        }));
        assert_eq!(reply["nonce"], "n1");
        assert_eq!(reply["data"]["details"], "Ranked");
        let (pid, a) = change.unwrap();
        assert_eq!(pid, Some(42));
        let a = a.unwrap();
        assert_eq!(a["timestamps"]["start"], 1_700_000_000_000u64);
        assert!(a.get("secrets").is_none());
        // Clearing.
        let (_, change) = handle_command(&json!({ "cmd": "SET_ACTIVITY", "args": { "pid": 42 } }));
        assert_eq!(change, Some((Some(42), None)));
        // Unknown commands get an error, not a crash.
        let (reply, change) = handle_command(&json!({ "cmd": "AUTHORIZE" }));
        assert_eq!(reply["evt"], "ERROR");
        assert!(change.is_none());
    }

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        write_frame(&mut a, OP_HANDSHAKE, &json!({ "v": 1, "client_id": "1" }))
            .await
            .unwrap();
        let (op, v) = read_frame(&mut b).await.unwrap();
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(v["client_id"], "1");
    }
}
