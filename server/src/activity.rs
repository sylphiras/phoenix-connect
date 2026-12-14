//! Rich presence: what someone is doing (playing a game, streaming, listening to music).
//!
//! Activities use Discord's shape so games and tools built for Discord rich presence map directly:
//! `{ type, name, details?, state?, timestamps?: { start?, end? }, assets?: { large_image?,
//! large_text?, small_image?, small_text? }, application_id?, url?, buttons?: [{ label, url }],
//! party?: { id?, size?: [current, max] } }`.
//!
//! Types: 0 Playing, 1 Streaming, 2 Listening, 3 Watching, 4 Custom status, 5 Competing.

use serde_json::{json, Map, Value};

pub const MAX_ACTIVITIES: usize = 5;

fn text(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?.trim();
    if s.is_empty() {
        return None;
    }
    Some(s.chars().take(max).collect())
}

fn web_url(v: &Value) -> Option<String> {
    let s = text(v, 512)?;
    (s.starts_with("https://") || s.starts_with("http://")).then_some(s)
}

/// Clean one activity from a client. Unknown fields are dropped and text is cut to length.
pub fn sanitize(v: &Value) -> Option<Value> {
    let ty = v.get("type").and_then(Value::as_u64).unwrap_or(0);
    if ty > 5 {
        return None;
    }
    let name = text(v.get("name")?, 128)?;
    let mut out = Map::new();
    out.insert("type".into(), json!(ty));
    out.insert("name".into(), json!(name));
    for key in ["details", "state"] {
        if let Some(t) = v.get(key).and_then(|x| text(x, 128)) {
            out.insert(key.into(), json!(t));
        }
    }
    if let Some(id) = v.get("application_id").and_then(|x| text(x, 32)) {
        out.insert("application_id".into(), json!(id));
    }
    if let Some(ts) = v.get("timestamps") {
        let mut t = Map::new();
        for key in ["start", "end"] {
            if let Some(n) = ts.get(key).and_then(Value::as_u64) {
                t.insert(key.into(), json!(n));
            }
        }
        if !t.is_empty() {
            out.insert("timestamps".into(), Value::Object(t));
        }
    }
    if let Some(a) = v.get("assets") {
        let mut t = Map::new();
        for key in ["large_image", "large_text", "small_image", "small_text"] {
            if let Some(s) = a.get(key).and_then(|x| text(x, 256)) {
                t.insert(key.into(), json!(s));
            }
        }
        if !t.is_empty() {
            out.insert("assets".into(), Value::Object(t));
        }
    }
    if let Some(p) = v.get("party") {
        let mut t = Map::new();
        if let Some(id) = p.get("id").and_then(|x| text(x, 128)) {
            t.insert("id".into(), json!(id));
        }
        if let Some(size) = p.get("size").and_then(Value::as_array) {
            if let (Some(cur), Some(max)) = (
                size.first().and_then(Value::as_u64),
                size.get(1).and_then(Value::as_u64),
            ) {
                t.insert("size".into(), json!([cur.min(max), max]));
            }
        }
        if !t.is_empty() {
            out.insert("party".into(), Value::Object(t));
        }
    }
    if ty == 1 {
        if let Some(u) = v.get("url").and_then(web_url) {
            out.insert("url".into(), json!(u));
        }
    }
    if let Some(buttons) = v.get("buttons").and_then(Value::as_array) {
        let list: Vec<Value> = buttons
            .iter()
            .filter_map(|b| {
                Some(json!({ "label": text(b.get("label")?, 32)?, "url": web_url(b.get("url")?)? }))
            })
            .take(2)
            .collect();
        if !list.is_empty() {
            out.insert("buttons".into(), json!(list));
        }
    }
    Some(Value::Object(out))
}

/// Clean a client's whole activity list.
pub fn sanitize_all(v: &Value) -> Vec<Value> {
    v.as_array()
        .map(|a| a.iter().filter_map(sanitize).take(MAX_ACTIVITIES).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_activities() {
        let list = sanitize_all(&json!([
            { "type": 0, "name": "  Minecraft ", "details": "Survival", "timestamps": { "start": 1700000000000u64 },
              "assets": { "large_image": "world", "evil": "x" }, "party": { "size": [9, 4] }, "extra": true },
            { "type": 9, "name": "bad type" },
            { "type": 1, "name": "Live", "url": "javascript:alert(1)" },
            { "type": 2, "name": "" },
            { "name": "Defaults to playing", "buttons": [{ "label": "Join", "url": "https://x.test" }, { "label": "Bad", "url": "ftp://x" }] }
        ]));
        assert_eq!(list.len(), 3);
        assert_eq!(list[0]["name"], "Minecraft");
        assert_eq!(list[0]["assets"], json!({ "large_image": "world" }));
        assert_eq!(list[0]["party"]["size"], json!([4, 4]));
        assert!(list[0].get("extra").is_none());
        assert!(list[1].get("url").is_none());
        assert_eq!(list[2]["type"], 0);
        assert_eq!(list[2]["buttons"].as_array().unwrap().len(), 1);
        let many: Vec<Value> = (0..9).map(|i| json!({ "name": format!("g{i}") })).collect();
        assert_eq!(sanitize_all(&json!(many)).len(), MAX_ACTIVITIES);
    }
}

/// Games the desktop app can spot running, so they show as "Playing ..." without any setup.
/// Discord's shape: `[{ id, name, executables: [{ os: "win32" | "darwin" | "linux", name }] }]`.
pub async fn detectable() -> impl axum::response::IntoResponse {
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/json"),
            (axum::http::header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_str!("detectable.json"),
    )
}

#[cfg(test)]
mod detectable_tests {
    #[test]
    fn list_parses() {
        let v: serde_json::Value = serde_json::from_str(include_str!("detectable.json")).unwrap();
        let list = v.as_array().unwrap();
        assert!(list.len() > 50);
        for g in list {
            assert!(g["name"].is_string() && g["id"].is_string());
            assert!(!g["executables"].as_array().unwrap().is_empty(), "{}", g["name"]);
        }
    }
}
