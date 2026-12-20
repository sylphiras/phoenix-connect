//! Game detection: every 15 seconds, look at what's running and match it against the server's
//! list of known games (`GET /api/v1/applications/detectable`) and the games you added yourself.
//! What matches becomes your activity ("Playing Factorio"), merged with anything games report
//! through the local rich presence server (`rpc.rs`).
//!
//! Only process names are read, nothing else, and nothing leaves your device unless "Share my
//! activity" is on (the page decides; see `web/components/Activity.tsx`).

use crate::{bridge, settings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use sysinfo::{ProcessesToUpdate, System};
use tauri::{AppHandle, Manager};

const SCAN_EVERY: Duration = Duration::from_secs(15);
const MAX_ACTIVITIES: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegisteredGame {
    pub exe: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RunningApp {
    pub exe: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Detected {
    exe: String,
    name: String,
    pid: u32,
    start_ms: u64,
}

#[derive(Debug, Clone)]
struct RpcEntry {
    pid: Option<u32>,
    activity: Value,
}

#[derive(Default)]
struct Inner {
    /// Lower-case executable name -> game name, for this OS.
    detectable: HashMap<String, String>,
    registered: Option<Vec<RegisteredGame>>,
    detected: Vec<Detected>,
    rpc: HashMap<u64, RpcEntry>,
    running: Vec<RunningApp>,
    /// pid -> lower-case executable name, from the last scan.
    pids: HashMap<u32, String>,
    last_activities: Option<Value>,
    last_running: Option<Value>,
}

#[derive(Default)]
pub struct Games {
    inner: Mutex<Inner>,
    wake: Mutex<Option<mpsc::Sender<()>>>,
}

/// This OS's name in the detectable list.
fn os_key() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

/// Turn the server's list into exe -> name for this OS.
fn parse_detectable(list: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for g in list.as_array().into_iter().flatten() {
        let Some(name) = g["name"].as_str() else {
            continue;
        };
        for e in g["executables"].as_array().into_iter().flatten() {
            if e["os"].as_str() == Some(os_key()) {
                if let Some(exe) = e["name"].as_str() {
                    out.insert(exe.to_lowercase(), name.to_owned());
                }
            }
        }
    }
    out
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Places system programs live; they're never offered as games.
fn is_system_path(p: &Path) -> bool {
    let s = p.to_string_lossy().to_lowercase().replace('\\', "/");
    const STARTS: &[&str] = &[
        "c:/windows/",
        "/usr/",
        "/bin/",
        "/sbin/",
        "/lib",
        "/snap/core",
        "/system/",
        "/library/apple/",
        "/opt/google/chrome",
        "/applications/safari.app",
    ];
    const ANYWHERE: &[&str] = &["/program files/common files/", "/windowsapps/microsoft."];
    STARTS.iter().any(|x| s.starts_with(x)) || ANYWHERE.iter().any(|x| s.contains(x))
}

impl Games {
    fn registered_or_load(&self, app: &AppHandle, inner: &mut Inner) -> Vec<RegisteredGame> {
        if inner.registered.is_none() {
            inner.registered = Some(settings::read_json(app, "games.json").unwrap_or_default());
        }
        inner.registered.clone().unwrap_or_default()
    }

    pub fn registered(&self, app: &AppHandle) -> Vec<RegisteredGame> {
        let mut inner = self.inner.lock().unwrap();
        self.registered_or_load(app, &mut inner)
    }

    pub fn set_registered(&self, app: &AppHandle, games: Value) {
        let Ok(mut list) = serde_json::from_value::<Vec<RegisteredGame>>(games) else {
            return;
        };
        list.truncate(200);
        for g in &mut list {
            g.name = g.name.trim().chars().take(128).collect();
            g.exe = g.exe.trim().chars().take(260).collect();
        }
        list.retain(|g| !g.exe.is_empty());
        settings::write_json(app, "games.json", &list);
        self.inner.lock().unwrap().registered = Some(list);
        self.rescan(app);
    }

    pub fn set_detectable(&self, app: &AppHandle, list: Value) {
        let map = parse_detectable(&list);
        if !map.is_empty() {
            self.inner.lock().unwrap().detectable = map;
            self.rescan(app);
        }
    }

    pub fn running(&self) -> Vec<RunningApp> {
        self.inner.lock().unwrap().running.clone()
    }

    /// True while a game is detected or reporting rich presence.
    pub fn playing(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        !inner.detected.is_empty() || inner.rpc.values().any(|e| !e.activity.is_null())
    }

    /// Scan again now, and send the activities even if they didn't change.
    pub fn rescan(&self, _app: &AppHandle) {
        self.inner.lock().unwrap().last_activities = None;
        if let Some(tx) = self.wake.lock().unwrap().as_ref() {
            let _ = tx.send(());
        }
    }

    /// A game's rich presence changed (None when it disconnects or clears it).
    pub fn set_rpc(&self, app: &AppHandle, conn: u64, pid: Option<u32>, activity: Option<Value>) {
        {
            let mut inner = self.inner.lock().unwrap();
            match activity {
                Some(a) => {
                    inner.rpc.insert(conn, RpcEntry { pid, activity: a });
                }
                None => {
                    inner.rpc.remove(&conn);
                }
            }
        }
        self.publish(app);
    }

    fn scan(&self, app: &AppHandle, sys: &mut System) {
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let me = std::process::id();
        let mut pids = HashMap::new();
        let mut running: HashMap<String, RunningApp> = HashMap::new();
        let mut found: Vec<Detected> = Vec::new();
        let mut inner = self.inner.lock().unwrap();
        let registered = self.registered_or_load(app, &mut inner);
        let previous = inner.detected.clone();
        for (pid, p) in sys.processes() {
            let pid = pid.as_u32();
            if pid == me {
                continue;
            }
            // Linux cuts process names to 15 characters, so prefer the executable's file name.
            let exe_name = p
                .exe()
                .and_then(|e| e.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.name().to_string_lossy().to_string());
            let key = exe_name.to_lowercase();
            pids.insert(pid, key.clone());
            let reg = registered.iter().find(|g| g.exe.to_lowercase() == key);
            let name = match reg {
                Some(g) if !g.enabled => None,
                Some(g) => Some(g.name.clone()),
                None => inner.detectable.get(&key).cloned(),
            };
            if let Some(name) = name {
                if !found.iter().any(|d| d.exe == key) {
                    let start_ms = previous
                        .iter()
                        .find(|d| d.exe == key)
                        .map(|d| d.start_ms)
                        .unwrap_or_else(|| {
                            p.start_time().saturating_mul(1000).max(1).min(now_ms())
                        });
                    found.push(Detected {
                        exe: key.clone(),
                        name,
                        pid,
                        start_ms,
                    });
                }
            }
            if let Some(path) = p.exe() {
                if !is_system_path(path) && !running.contains_key(&key) {
                    running.insert(
                        key.clone(),
                        RunningApp {
                            exe: exe_name.clone(),
                            name: inner.detectable.get(&key).cloned(),
                        },
                    );
                }
            }
        }
        let mut running: Vec<RunningApp> = running.into_values().collect();
        running.sort_by_key(|a| a.exe.to_lowercase());
        running.truncate(300);
        found.sort_by_key(|a| a.start_ms);
        inner.pids = pids;
        inner.detected = found;
        let running_json = json!(running);
        let running_changed = inner.last_running.as_ref() != Some(&running_json);
        inner.running = running;
        inner.last_running = Some(running_json.clone());
        drop(inner);
        if running_changed {
            bridge::emit(
                app,
                "main",
                json!({ "type": "running_games", "games": running_json }),
            );
        }
        self.publish(app);
    }

    /// Work out the activity list and send it to the page if it changed.
    fn publish(&self, app: &AppHandle) {
        let (activities, changed, playing) = {
            let mut inner = self.inner.lock().unwrap();
            let list = activities(&inner.detected, &inner.rpc, |pid| name_for_pid(&inner, pid));
            let v = json!(list);
            let changed = inner.last_activities.as_ref() != Some(&v);
            inner.last_activities = Some(v.clone());
            (v, changed, !list.is_empty())
        };
        if changed {
            bridge::emit(
                app,
                "main",
                json!({ "type": "activities", "activities": activities }),
            );
            crate::overlay::games_changed(app, playing);
        }
    }
}

/// The game a process is, for naming rich presence from games that don't say: a game you
/// registered, a known game, or else the program's name.
fn name_for_pid(inner: &Inner, pid: u32) -> Option<String> {
    let exe = inner.pids.get(&pid)?;
    if let Some(g) = inner
        .registered
        .iter()
        .flatten()
        .find(|g| g.exe.to_lowercase() == *exe)
    {
        return Some(g.name.clone());
    }
    if let Some(n) = inner.detectable.get(exe) {
        return Some(n.clone());
    }
    Path::new(exe)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
}

/// Rich presence from games first, then detected games that aren't already reporting.
fn activities(
    detected: &[Detected],
    rpc: &HashMap<u64, RpcEntry>,
    name_of_pid: impl Fn(u32) -> Option<String>,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut covered: Vec<u32> = Vec::new();
    let mut entries: Vec<(&u64, &RpcEntry)> = rpc.iter().collect();
    entries.sort_by_key(|(id, _)| **id);
    for (_, e) in entries {
        let mut a = e.activity.clone();
        if a.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            let name = e
                .pid
                .and_then(&name_of_pid)
                .unwrap_or_else(|| "a game".to_owned());
            a["name"] = json!(name);
        }
        if a.get("type").is_none() {
            a["type"] = json!(0);
        }
        if let Some(pid) = e.pid {
            covered.push(pid);
        }
        out.push(a);
    }
    for d in detected {
        if covered.contains(&d.pid) || out.iter().any(|a| a["name"] == d.name.as_str()) {
            continue;
        }
        out.push(json!({ "type": 0, "name": d.name, "timestamps": { "start": d.start_ms } }));
    }
    out.truncate(MAX_ACTIVITIES);
    out
}

/// Start scanning in the background.
pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    let state = app.state::<crate::AppState>();
    *state.games.wake.lock().unwrap() = Some(tx);
    {
        // Start with the list that ships with the app; the server's list replaces it.
        let bundled: Value =
            serde_json::from_str(include_str!("../../../server/src/detectable.json"))
                .unwrap_or(Value::Null);
        state.games.inner.lock().unwrap().detectable = parse_detectable(&bundled);
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("game-detection".into())
        .spawn(move || {
            let Ok(mut sys) = System::new() else {
                eprintln!("game detection isn't available on this system");
                return;
            };
            loop {
                app.state::<crate::AppState>().games.scan(&app, &mut sys);
                // Wait for the next scan, or an early one when asked.
                let _ = rx.recv_timeout(SCAN_EVERY);
            }
        })
        .expect("game detection thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detectable_for_this_os() {
        let list = json!([
            { "name": "Factorio", "executables": [{ "os": "win32", "name": "Factorio.exe" }, { "os": "linux", "name": "factorio" }, { "os": "darwin", "name": "factorio" }] },
            { "name": "Bad" }
        ]);
        let map = parse_detectable(&list);
        let key = if cfg!(windows) {
            "factorio.exe"
        } else {
            "factorio"
        };
        assert_eq!(map.get(key).map(String::as_str), Some("Factorio"));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn bundled_list_parses() {
        let v: Value =
            serde_json::from_str(include_str!("../../../server/src/detectable.json")).unwrap();
        assert!(!parse_detectable(&v).is_empty());
    }

    #[test]
    fn rpc_wins_over_detection() {
        let detected = vec![
            Detected {
                exe: "factorio".into(),
                name: "Factorio".into(),
                pid: 10,
                start_ms: 5,
            },
            Detected {
                exe: "celeste".into(),
                name: "Celeste".into(),
                pid: 11,
                start_ms: 6,
            },
        ];
        let mut rpc = HashMap::new();
        rpc.insert(
            1,
            RpcEntry {
                pid: Some(10),
                activity: json!({ "details": "Building a base" }),
            },
        );
        let list = activities(&detected, &rpc, |pid| {
            (pid == 10).then(|| "Factorio".to_owned())
        });
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["name"], "Factorio");
        assert_eq!(list[0]["details"], "Building a base");
        assert_eq!(list[0]["type"], 0);
        assert_eq!(list[1]["name"], "Celeste");
        assert_eq!(list[1]["timestamps"]["start"], 6);
    }

    #[test]
    fn system_paths() {
        assert!(is_system_path(Path::new(
            "C:\\Windows\\System32\\svchost.exe"
        )));
        assert!(is_system_path(Path::new("/usr/bin/bash")));
        assert!(!is_system_path(Path::new(
            "/home/me/.steam/steamapps/common/Factorio/bin/x64/factorio"
        )));
        assert!(!is_system_path(Path::new(
            "D:\\Games\\Factorio\\bin\\x64\\factorio.exe"
        )));
    }
}
