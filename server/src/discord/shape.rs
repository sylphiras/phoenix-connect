//! Turn Phoenix JSON into the shapes Discord libraries expect.
//!
//! Phoenix objects are already close to Discord's (same snowflake strings, permission bits,
//! channel types, and component/embed input). The differences are mostly names (`server_id`
//! becomes `guild_id`, `nickname` becomes `nick`) and fields Discord libraries read without
//! checking (`discriminator`, `managed`, `features`, ...).

use crate::state::AppState;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Rename `server_id` to `guild_id` everywhere in a value.
pub fn rename_server_ids(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if let Some(sid) = map.remove("server_id") {
                map.entry("guild_id").or_insert(sid);
            }
            for (_, child) in map.iter_mut() {
                rename_server_ids(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(rename_server_ids),
        _ => {}
    }
}

fn absolute(state: &AppState, url: &str) -> String {
    if url.starts_with('/') {
        format!("{}{url}", state.cfg.server.public_url.trim_end_matches('/'))
    } else {
        url.to_owned()
    }
}

fn str_or_null(v: Option<&Value>) -> Value {
    v.cloned().filter(|v| !v.is_null()).unwrap_or(Value::Null)
}

pub fn user(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    let display = str_or_null(map.get("display_name"));
    map.insert("global_name".into(), display);
    map.entry("discriminator").or_insert(json!("0"));
    if let Some(Value::String(url)) = map.get("avatar_url").cloned() {
        map.insert("avatar_url".into(), json!(absolute(state, &url)));
    }
    // Discord sends an image hash here; Phoenix has full URLs, kept in `avatar_url`.
    map.insert("avatar".into(), Value::Null);
    map.insert("banner".into(), Value::Null);
    map.entry("bot").or_insert(json!(false));
    map.entry("system").or_insert(json!(false));
    map.entry("public_flags").or_insert(json!(0));
    map.entry("flags").or_insert(json!(0));
    map.entry("accent_color").or_insert(Value::Null);
    map.entry("avatar_decoration_data").or_insert(Value::Null);
    for k in ["badges", "staff_rank", "bio", "pronouns", "status_text", "banner_url", "settings", "email"] {
        map.remove(k);
    }
}

pub fn member(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    if let Some(nick) = map.remove("nickname") {
        map.insert("nick".into(), nick);
    }
    map.entry("nick").or_insert(Value::Null);
    map.entry("avatar").or_insert(Value::Null);
    map.entry("banner").or_insert(Value::Null);
    map.entry("premium_since").or_insert(Value::Null);
    map.entry("deaf").or_insert(json!(false));
    map.entry("mute").or_insert(json!(false));
    map.entry("flags").or_insert(json!(0));
    map.entry("pending").or_insert(json!(false));
    map.entry("communication_disabled_until").or_insert(Value::Null);
    map.remove("status");
    if let Some(sid) = map.remove("server_id") {
        map.insert("guild_id".into(), sid);
    }
    if let Some(u) = map.get_mut("user") {
        user(state, u);
    }
}

pub fn role(v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    let bot = map.remove("bot_id").filter(|b| !b.is_null());
    map.insert("managed".into(), json!(bot.is_some()));
    if let Some(b) = bot {
        map.insert("tags".into(), json!({ "bot_id": b }));
    }
    map.remove("server_id");
    map.entry("icon").or_insert(Value::Null);
    map.entry("unicode_emoji").or_insert(Value::Null);
    map.entry("flags").or_insert(json!(0));
    let color = map.get("color").cloned().unwrap_or(json!(0));
    map.entry("colors").or_insert(json!({ "primary_color": color, "secondary_color": null, "tertiary_color": null }));
    if let Some(Value::Number(n)) = map.get("permissions").cloned() {
        map.insert("permissions".into(), json!(n.to_string()));
    }
}

pub fn emoji(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    map.remove("server_id");
    if let Some(Value::String(url)) = map.get("url").cloned() {
        map.insert("url".into(), json!(absolute(state, &url)));
    }
    if let Some(c) = map.remove("creator_id").filter(|c| !c.is_null()) {
        map.insert("user".into(), json!({ "id": c, "username": "", "discriminator": "0", "avatar": null, "global_name": null }));
    }
    map.entry("roles").or_insert(json!([]));
    map.entry("require_colons").or_insert(json!(true));
    map.entry("managed").or_insert(json!(false));
    map.entry("available").or_insert(json!(true));
    map.entry("animated").or_insert(json!(false));
}

/// "👍" or "name:id" (how Phoenix stores reactions) to a Discord emoji object.
pub fn reaction_emoji(s: &str) -> Value {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.as_slice() {
        [name, id] if id.chars().all(|c| c.is_ascii_digit()) => json!({ "id": id, "name": name }),
        ["a", name, id] if id.chars().all(|c| c.is_ascii_digit()) => json!({ "id": id, "name": name, "animated": true }),
        _ => json!({ "id": null, "name": s }),
    }
}

/// Discord's reaction path segment is `name:id` for custom emoji, like Phoenix; `a:name:id` is
/// accepted too.
pub fn reaction_path(s: &str) -> String {
    match s.split(':').collect::<Vec<_>>().as_slice() {
        ["a", name, id] => format!("{name}:{id}"),
        _ => s.to_owned(),
    }
}

pub fn channel(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    if let Some(sid) = map.remove("server_id") {
        if !sid.is_null() {
            map.insert("guild_id".into(), sid);
        }
    }
    if let Some(s) = map.remove("slowmode_seconds") {
        map.insert("rate_limit_per_user".into(), s);
    }
    if let Some(s) = map.remove("default_sort") {
        map.insert("default_sort_order".into(), s);
    }
    let kind = map.get("type").and_then(Value::as_u64).unwrap_or(0);
    if kind != 1 && kind != 3 {
        map.entry("permission_overwrites").or_insert(json!([]));
        map.entry("nsfw").or_insert(json!(false));
    }
    map.entry("flags").or_insert(json!(0));
    if let Some(Value::Array(rs)) = map.get_mut("recipients") {
        for r in rs {
            user(state, r);
        }
    }
    if matches!(kind, 2 | 13) {
        map.entry("bitrate").or_insert(json!(64000));
        map.entry("user_limit").or_insert(json!(0));
        map.entry("rtc_region").or_insert(Value::Null);
        map.entry("video_quality_mode").or_insert(json!(1));
        map.entry("rate_limit_per_user").or_insert(json!(0));
    }
    if matches!(kind, 15 | 16) {
        map.entry("available_tags").or_insert(json!([]));
        map.entry("default_reaction_emoji").or_insert(Value::Null);
        map.entry("default_thread_rate_limit_per_user").or_insert(json!(0));
        map.entry("default_forum_layout").or_insert(json!(0));
    }
    if matches!(kind, 11 | 12) {
        map.entry("message_count").or_insert(json!(0));
        map.entry("member_count").or_insert(json!(0));
        map.entry("total_message_sent").or_insert(json!(0));
    }
}

fn hex_color(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
}

/// Phoenix stores embeds flat; Discord nests author, footer, image, and thumbnail.
pub fn embed(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    let mut out = Map::new();
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("rich").to_owned();
    out.insert("type".into(), json!(if kind == "link" { "link" } else { kind.as_str() }));
    for k in ["title", "description", "timestamp", "fields"] {
        if let Some(x) = map.remove(k) {
            out.insert(k.into(), x);
        }
    }
    if let Some(Value::String(u)) = map.get("url") {
        if !u.is_empty() {
            out.insert("url".into(), json!(u));
        }
    }
    match map.get("color") {
        Some(Value::String(c)) => {
            if let Some(n) = hex_color(c) {
                out.insert("color".into(), json!(n));
            }
        }
        Some(Value::Number(n)) => {
            out.insert("color".into(), json!(n));
        }
        _ => {}
    }
    let size = |m: &Map<String, Value>| (m.get("width").cloned(), m.get("height").cloned());
    if let Some(Value::String(img)) = map.get("image") {
        let (w, h) = size(map);
        let img = absolute(state, img);
        out.insert("image".into(), json!({ "url": img, "proxy_url": img, "width": w, "height": h }));
    }
    if let Some(Value::String(t)) = map.get("thumbnail") {
        let t = absolute(state, t);
        out.insert("thumbnail".into(), json!({ "url": t, "proxy_url": t }));
    }
    if let Some(name) = map.get("author_name").filter(|n| !n.is_null()) {
        out.insert("author".into(), json!({ "name": name, "url": map.get("author_url"), "icon_url": map.get("author_icon") }));
    }
    if let Some(text) = map.get("footer_text").filter(|n| !n.is_null()) {
        out.insert("footer".into(), json!({ "text": text, "icon_url": map.get("footer_icon") }));
    }
    if let Some(site) = map.get("site_name").filter(|n| !n.is_null()) {
        out.insert("provider".into(), json!({ "name": site }));
    }
    *v = Value::Object(out);
}

pub fn attachment(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    if let Some(Value::String(url)) = map.get("url").cloned() {
        let url = absolute(state, &url);
        map.insert("url".into(), json!(url));
        map.insert("proxy_url".into(), json!(url));
    }
    if let Some(d) = map.remove("duration_secs") {
        map.insert("duration_secs".into(), d);
    }
    map.entry("flags").or_insert(json!(0));
}

/// Look up users by id, once per id.
pub async fn users_by_id(state: &AppState, ids: &[String]) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    for id in ids {
        if out.contains_key(id) {
            continue;
        }
        let Some(n) = crate::ids::parse(id) else { continue };
        if let Ok(Some(u)) = crate::models::load_user(&state.db, n).await {
            let mut v = serde_json::to_value(u).unwrap_or(Value::Null);
            user(state, &mut v);
            out.insert(id.clone(), v);
        }
    }
    out
}

pub async fn message(state: &AppState, v: &mut Value) {
    // Mentions are ids in Phoenix and user objects in Discord.
    let ids: Vec<String> = v["mentions"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let found = users_by_id(state, &ids).await;
    let Some(map) = v.as_object_mut() else { return };
    map.insert(
        "mentions".into(),
        json!(ids.iter().filter_map(|i| found.get(i).cloned()).collect::<Vec<_>>()),
    );
    if let Some(sid) = map.remove("server_id") {
        if !sid.is_null() {
            map.insert("guild_id".into(), sid);
        }
    }
    if let Some(t) = map.remove("created_at") {
        map.insert("timestamp".into(), t);
    }
    if let Some(t) = map.remove("edited_at") {
        map.insert("edited_timestamp".into(), t);
    }
    map.entry("edited_timestamp").or_insert(Value::Null);
    map.entry("tts").or_insert(json!(false));
    map.entry("mention_everyone").or_insert(json!(false));
    map.entry("mention_roles").or_insert(json!([]));
    map.entry("pinned").or_insert(json!(false));
    map.entry("flags").or_insert(json!(0));
    map.entry("components").or_insert(json!([]));
    if let Some(a) = map.get_mut("author") {
        user(state, a);
    }
    if let Some(Value::Array(atts)) = map.get_mut("attachments") {
        for a in atts {
            attachment(state, a);
        }
    }
    if let Some(Value::Array(es)) = map.get_mut("embeds") {
        for e in es {
            embed(state, e);
        }
    }
    if let Some(Value::Array(rs)) = map.get_mut("reactions") {
        for r in rs.iter_mut() {
            let name = r["emoji"].as_str().unwrap_or_default().to_owned();
            let count = r["count"].clone();
            r["emoji"] = reaction_emoji(&name);
            r["count_details"] = json!({ "burst": 0, "normal": count });
            r["burst_colors"] = json!([]);
            r["me_burst"] = json!(false);
            r["burst_count"] = json!(0);
        }
    }
    let reply = map.remove("reply_to_id").filter(|r| !r.is_null());
    if let Some(reply) = reply {
        let reference = json!({
            "type": 0,
            "message_id": reply,
            "channel_id": map.get("channel_id"),
            "guild_id": map.get("guild_id"),
        });
        map.insert("message_reference".into(), reference);
        map.entry("referenced_message").or_insert(Value::Null);
        if map.get("type").and_then(Value::as_u64) == Some(0) {
            map.insert("type".into(), json!(19));
        }
    }
    if let Some(fwd) = map.remove("forwarded").filter(|f| !f.is_null()) {
        map.insert("message_reference".into(), json!({
            "type": 1,
            "message_id": fwd.get("message_id"),
            "channel_id": fwd.get("channel_id"),
            "guild_id": fwd.get("server_id"),
        }));
        map.insert("message_snapshots".into(), json!([{ "message": {
            "content": fwd.get("content").cloned().unwrap_or(json!("")),
            "embeds": [], "attachments": [], "type": 0, "flags": 0,
            "timestamp": fwd.get("created_at"),
        } }]));
    }
    if let Some(t) = map.get_mut("thread") {
        if t.is_object() {
            channel(state, t);
        }
    }
    if let Some(meta) = map.get_mut("interaction_metadata").filter(|m| m.is_object()) {
        if let Some(u) = meta.get_mut("user") {
            user(state, u);
        }
        if meta.get("authorizing_integration_owners").is_none() {
            meta["authorizing_integration_owners"] = json!({});
        }
        let legacy = json!({ "id": meta["id"], "type": meta["type"], "name": meta["command_name"], "user": meta["user"] });
        map.insert("interaction".into(), legacy);
    }
    if let Some(p) = map.get_mut("poll") {
        if p.is_object() {
            poll(p);
        }
    }
}

/// Phoenix poll output to Discord's poll object.
pub fn poll(v: &mut Value) {
    let answers = v["answers"].as_array().cloned().unwrap_or_default();
    let emoji = |e: &Value| e.as_str().map(reaction_emoji);
    let expiry = v["expires_at"].clone();
    let finished = expiry
        .as_str()
        .and_then(|e| chrono::DateTime::parse_from_rfc3339(e).ok())
        .map(|e| e < chrono::Utc::now())
        .unwrap_or(false);
    *v = json!({
        "question": { "text": v["question"] },
        "answers": answers.iter().map(|a| json!({
            "answer_id": a["id"],
            "poll_media": { "text": a["text"], "emoji": emoji(&a["emoji"]) },
        })).collect::<Vec<_>>(),
        "expiry": expiry,
        "allow_multiselect": v["allow_multiselect"],
        "layout_type": 1,
        "results": {
            "is_finalized": finished,
            "answer_counts": answers.iter().map(|a| json!({
                "id": a["id"], "count": a["count"], "me_voted": a["me"],
            })).collect::<Vec<_>>(),
        },
    });
}

/// Discord poll input (`question.text`, `answers[].poll_media`) to Phoenix's.
pub fn poll_input(v: &Value) -> Value {
    let emoji = |e: &Value| -> Value {
        match (e["id"].as_str(), e["name"].as_str()) {
            (Some(id), Some(name)) => json!(format!("{name}:{id}")),
            (None, Some(name)) => json!(name),
            _ => Value::Null,
        }
    };
    json!({
        "question": v["question"]["text"].as_str().or(v["question"].as_str()).unwrap_or_default(),
        "answers": v["answers"].as_array().map(|a| a.iter().map(|a| json!({
            "text": a["poll_media"]["text"].as_str().unwrap_or_default(),
            "emoji": emoji(&a["poll_media"]["emoji"]),
        })).collect::<Vec<_>>()).unwrap_or_default(),
        "duration": v.get("duration").cloned().unwrap_or(json!(24)),
        "allow_multiselect": v["allow_multiselect"].as_bool().unwrap_or(false),
    })
}

pub fn guild_base(v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    let community = map.get("community").and_then(Value::as_bool).unwrap_or(false);
    let discoverable = map.get("discoverable").and_then(Value::as_bool).unwrap_or(false);
    let mut features = vec![];
    if community {
        features.push("COMMUNITY");
        features.push("NEWS");
    }
    if discoverable {
        features.push("DISCOVERABLE");
    }
    if map.get("welcome_screen").map(|w| !w.is_null()).unwrap_or(false) {
        features.push("WELCOME_SCREEN_ENABLED");
    }
    map.insert("features".into(), json!(features));
    if let Some(Value::String(url)) = map.get("icon_url").cloned() {
        map.insert("icon_url".into(), json!(url));
    }
    map.insert("icon".into(), Value::Null);
    for (k, d) in [
        ("splash", Value::Null),
        ("discovery_splash", Value::Null),
        ("banner", Value::Null),
        ("afk_channel_id", Value::Null),
        ("afk_timeout", json!(300)),
        ("widget_enabled", json!(false)),
        ("default_message_notifications", json!(1)),
        ("explicit_content_filter", json!(0)),
        ("application_id", Value::Null),
        ("system_channel_flags", json!(0)),
        ("public_updates_channel_id", Value::Null),
        ("safety_alerts_channel_id", Value::Null),
        ("max_members", json!(250000)),
        ("max_video_channel_users", json!(25)),
        ("vanity_url_code", Value::Null),
        ("premium_tier", json!(0)),
        ("premium_subscription_count", json!(0)),
        ("preferred_locale", json!("en-US")),
        ("nsfw_level", json!(0)),
        ("premium_progress_bar_enabled", json!(false)),
        ("emojis", json!([])),
        ("stickers", json!([])),
        ("roles", json!([])),
    ] {
        map.entry(k).or_insert(d);
    }
    for k in ["screening", "joins_paused_until", "raid_protection", "alert_channel_id", "discovery_category", "discovery_keywords", "join_messages", "community", "discoverable"] {
        map.remove(k);
    }
}

/// A guild for REST (`GET /guilds/{id}`): the server, its roles, and its emoji.
pub async fn guild_rest(state: &AppState, v: &mut Value) {
    let Some(sid) = v["id"].as_str().and_then(crate::ids::parse) else { return };
    if v.get("roles").is_none() {
        if let Ok(roles) = crate::models::load_roles(&state.db, sid).await {
            v["roles"] = serde_json::to_value(roles).unwrap_or(json!([]));
        }
    }
    if v.get("emojis").is_none() {
        if let Ok(e) = crate::routes::expression::load_emojis(&state.db, sid).await {
            v["emojis"] = serde_json::to_value(e).unwrap_or(json!([]));
        }
    }
    guild_parts(state, v);
}

fn guild_parts(state: &AppState, v: &mut Value) {
    guild_base(v);
    if let Some(Value::Array(rs)) = v.get_mut("roles") {
        rs.iter_mut().for_each(role);
    }
    if let Some(Value::Array(es)) = v.get_mut("emojis") {
        for e in es {
            emoji(state, e);
        }
    }
    if let Some(Value::Array(ss)) = v.get_mut("stickers") {
        for s in ss {
            sticker(state, s);
        }
    }
}

pub fn sticker(state: &AppState, v: &mut Value) {
    rename_server_ids(v);
    let Some(map) = v.as_object_mut() else { return };
    if let Some(Value::String(url)) = map.get("url").cloned() {
        map.insert("url".into(), json!(absolute(state, &url)));
    }
    map.entry("type").or_insert(json!(2));
    map.entry("format_type").or_insert(json!(1));
    map.entry("available").or_insert(json!(true));
    map.entry("tags").or_insert(json!(""));
}

/// The full GUILD_CREATE payload from `gateway::server_payload`.
pub fn guild_create(state: &AppState, v: &mut Value, member_count: i64, presences: Vec<Value>) {
    let channels = v.get_mut("channels").map(Value::take).unwrap_or(json!([]));
    let threads = v.get_mut("threads").map(Value::take).unwrap_or(json!([]));
    let me = v.get_mut("member").map(Value::take).unwrap_or(Value::Null);
    let sounds = v.get_mut("soundboard_sounds").map(Value::take).unwrap_or(json!([]));
    let joined_at = me.get("joined_at").cloned().unwrap_or(Value::Null);
    let id = v["id"].clone();
    for k in ["joined_threads", "permissions"] {
        if let Some(m) = v.as_object_mut() {
            m.remove(k);
        }
    }
    guild_parts(state, v);
    let mut channels = channels;
    if let Value::Array(cs) = &mut channels {
        for c in cs {
            channel(state, c);
        }
    }
    let mut threads = threads;
    if let Value::Array(ts) = &mut threads {
        for t in ts {
            channel(state, t);
        }
    }
    let mut me = me;
    if !me.is_null() {
        member(state, &mut me);
        if let Some(m) = me.as_object_mut() {
            m.remove("guild_id");
        }
    }
    let mut sounds = sounds;
    rename_server_ids(&mut sounds);
    let map = v.as_object_mut().expect("guild is an object");
    map.insert("channels".into(), channels);
    map.insert("threads".into(), threads);
    map.insert("members".into(), if me.is_null() { json!([]) } else { json!([me]) });
    map.insert("member_count".into(), json!(member_count));
    map.insert("joined_at".into(), joined_at);
    map.insert("large".into(), json!(member_count > 250));
    map.insert("unavailable".into(), json!(false));
    map.insert("presences".into(), json!(presences));
    map.insert("voice_states".into(), json!([]));
    map.insert("stage_instances".into(), json!([]));
    map.insert("guild_scheduled_events".into(), json!([]));
    map.insert("soundboard_sounds".into(), sounds);
    map.insert("id".into(), id);
}

pub fn application(state: &AppState, v: &mut Value) {
    let Some(map) = v.as_object_mut() else { return };
    if let Some(o) = map.get_mut("owner") {
        user(state, o);
    }
    if let Some(b) = map.get_mut("bot") {
        user(state, b);
    }
    map.entry("summary").or_insert(json!(""));
    map.entry("team").or_insert(Value::Null);
    map.entry("rpc_origins").or_insert(json!([]));
    map.entry("tags").or_insert(json!([]));
    map.insert("icon".into(), Value::Null);
    if let Some(u) = map.remove("interactions_endpoint_url") {
        map.insert("interactions_endpoint_url".into(), u);
    }
    let install = map.get("install_params").cloned().unwrap_or(Value::Null);
    map.entry("integration_types_config").or_insert(json!({ "0": { "oauth2_install_params": install } }));
}

/// An error from Phoenix (`{ code, message }`) in Discord's form (`{ code: number, message }`).
pub fn error(status: u16, v: &Value, route: &str) -> Value {
    let msg = v["message"].as_str().unwrap_or("Something went wrong.");
    let code = match status {
        401 => 0,
        403 => 50013,
        404 => {
            let r = route;
            if r.contains("/messages/{id}") {
                10008
            } else if r.contains("/members/{id}") {
                10007
            } else if r.contains("/roles/{id}") {
                10011
            } else if r.contains("/webhooks/") {
                10015
            } else if r.contains("/bans/{id}") {
                10026
            } else if r.contains("/emojis/{id}") {
                10014
            } else if r.contains("/commands/{id}") {
                10063
            } else if r.contains("/interactions/") {
                10062
            } else if r.starts_with("/channels/") {
                10003
            } else if r.starts_with("/guilds/") {
                10004
            } else if r.starts_with("/users/") {
                10013
            } else if r.starts_with("/invites/") {
                10006
            } else {
                0
            }
        }
        400 => 50035,
        _ => 0,
    };
    let message = match status {
        401 => "401: Unauthorized".to_owned(),
        403 => format!("Missing Permissions: {msg}"),
        _ => msg.to_owned(),
    };
    json!({ "code": code, "message": message })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_emoji_forms() {
        assert_eq!(reaction_emoji("👍"), json!({ "id": null, "name": "👍" }));
        assert_eq!(reaction_emoji("party:123"), json!({ "id": "123", "name": "party" }));
        assert_eq!(reaction_path("a:party:123"), "party:123");
        assert_eq!(reaction_path("👍"), "👍");
    }

    #[test]
    fn roles_get_managed_and_tags() {
        let mut r = json!({ "id": "1", "server_id": "1", "name": "Bot", "color": 0, "permissions": "8", "bot_id": "5" });
        role(&mut r);
        assert_eq!(r["managed"], json!(true));
        assert_eq!(r["tags"]["bot_id"], json!("5"));
        assert!(r.get("server_id").is_none());
        let mut r = json!({ "id": "1", "name": "@everyone", "color": 0, "permissions": "8" });
        role(&mut r);
        assert_eq!(r["managed"], json!(false));
        assert!(r.get("tags").is_none());
    }

    #[test]
    fn server_ids_become_guild_ids() {
        let mut v = json!({ "server_id": "1", "data": [{ "server_id": "2" }] });
        rename_server_ids(&mut v);
        assert_eq!(v, json!({ "guild_id": "1", "data": [{ "guild_id": "2" }] }));
    }

    #[test]
    fn errors_get_discord_codes() {
        let e = error(404, &json!({ "code": "not_found", "message": "Message not found." }), "/channels/{id}/messages/{id}");
        assert_eq!(e["code"], json!(10008));
        let e = error(403, &json!({ "message": "No." }), "/guilds/{id}");
        assert_eq!(e["code"], json!(50013));
    }
}
