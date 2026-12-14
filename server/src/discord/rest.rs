//! Discord's REST API (`/api/v10`, `/api/v9`) on top of Phoenix's own.
//!
//! Most requests are rewritten (`guilds` → `servers`, Discord field names → Phoenix's), run
//! through the normal Phoenix routes so every permission check still applies, and the answer
//! is turned back into Discord's shape. A few endpoints Phoenix has no direct match for are
//! answered here. Everything a bot calls is counted for the compatibility checker.

use super::shape;
use crate::auth::{user_for_token, AuthUser};
use crate::perms;
use crate::state::AppState;
use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, Multipart, State};
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tower::ServiceExt;

static API: OnceLock<Router> = OnceLock::new();

/// Give the compatibility layer the Phoenix API router it forwards to.
pub fn install(api: Router) {
    let _ = API.set(api);
}

/// What kind of object the Phoenix answer holds, so it can be reshaped.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    Raw,
    Empty,
    Message,
    Messages,
    Channel,
    Channels,
    Guild,
    Role,
    Roles,
    Members,
    User,
    Bans,
    Emoji,
    Emojis,
    App,
    Webhook,
    Webhooks,
    Invite,
    Invites,
    ThreadMembers,
}

/// How to turn a Discord request body into Phoenix's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum In {
    Pass,
    Message,
    EditMessage,
    Channel,
    Role,
    NewRole,
    Ban,
    Dm,
    Thread,
    Me,
}

struct Plan {
    method: Method,
    path: String,
    input: In,
    out: Out,
}

fn plan(method: &Method, raw: &[String], query: &str, me: Option<u64>) -> Option<Plan> {
    let s: Vec<&str> = raw.iter().map(String::as_str).collect();
    let me_id = me.map(|m| m.to_string()).unwrap_or_else(|| "@me".into());
    let q = |p: String| if query.is_empty() { p } else { format!("{p}?{query}") };
    let p = |m: Method, path: String, input: In, out: Out| Some(Plan { method: m, path, input, out });
    use Method as M;
    let m = method.clone();
    match (method, s.as_slice()) {
        // Users
        (&M::GET, ["users", "@me"]) => p(m, "/users/@me".into(), In::Pass, Out::User),
        (&M::PATCH, ["users", "@me"]) => p(m, "/users/@me".into(), In::Me, Out::User),
        (&M::GET, ["users", u]) => p(m, format!("/users/{u}"), In::Pass, Out::User),
        (&M::DELETE, ["users", "@me", "guilds", g]) => p(m, format!("/servers/{g}/members/@me"), In::Pass, Out::Empty),
        (&M::POST, ["users", "@me", "channels"]) => p(m, "/users/@me/channels".into(), In::Dm, Out::Channel),
        // Applications and commands
        (&M::GET, ["applications", "@me"]) | (&M::GET, ["oauth2", "applications", "@me"]) => {
            p(m, "/applications/@me".into(), In::Pass, Out::App)
        }
        (&M::GET, ["applications", a]) => p(m, format!("/applications/{a}"), In::Pass, Out::App),
        (&M::PATCH, ["applications", "@me"]) => p(m, format!("/applications/{me_id}"), In::Pass, Out::App),
        (_, ["applications", a, "commands"]) if matches!(*method, M::GET | M::POST | M::PUT) => {
            p(m, q(format!("/applications/{a}/commands")), In::Pass, Out::Raw)
        }
        (_, ["applications", a, "commands", c]) if matches!(*method, M::GET | M::PATCH | M::DELETE) => {
            p(m, format!("/applications/{a}/commands/{c}"), In::Pass, Out::Raw)
        }
        (_, ["applications", a, "guilds", g, "commands"]) if matches!(*method, M::GET | M::POST | M::PUT) => {
            p(m, q(format!("/applications/{a}/servers/{g}/commands")), In::Pass, Out::Raw)
        }
        (_, ["applications", a, "guilds", g, "commands", c]) if matches!(*method, M::GET | M::PATCH | M::DELETE) => {
            p(m, format!("/applications/{a}/servers/{g}/commands/{c}"), In::Pass, Out::Raw)
        }
        // Interactions and webhooks
        (&M::POST, ["interactions", i, t, "callback"]) => {
            p(m, format!("/interactions/{i}/{t}/callback"), In::Pass, Out::Empty)
        }
        (&M::POST, ["webhooks", w, t]) => p(m, q(format!("/webhooks/{w}/{t}")), In::Pass, Out::Message),
        (_, ["webhooks", w, t, "messages", id]) if matches!(*method, M::GET | M::PATCH | M::DELETE) => {
            let out = if *method == M::DELETE { Out::Empty } else { Out::Message };
            p(m, q(format!("/webhooks/{w}/{t}/messages/{id}")), In::Pass, out)
        }
        (_, ["webhooks", w]) if matches!(*method, M::GET | M::PATCH | M::DELETE) => {
            let out = if *method == M::DELETE { Out::Empty } else { Out::Webhook };
            p(m, format!("/webhooks/{w}"), In::Pass, out)
        }
        (&M::GET, ["webhooks", w, t]) => p(m, format!("/webhooks/{w}/{t}"), In::Pass, Out::Webhook),
        (&M::GET, ["channels", c, "webhooks"]) => p(m, format!("/channels/{c}/webhooks"), In::Pass, Out::Webhooks),
        (&M::POST, ["channels", c, "webhooks"]) => p(m, format!("/channels/{c}/webhooks"), In::Pass, Out::Webhook),
        (&M::GET, ["guilds", g, "webhooks"]) => p(m, format!("/servers/{g}/webhooks"), In::Pass, Out::Webhooks),
        // Channels and messages
        (&M::GET, ["channels", c]) => p(m, format!("/channels/{c}"), In::Pass, Out::Channel),
        (&M::PATCH, ["channels", c]) => p(m, format!("/channels/{c}"), In::Channel, Out::Channel),
        (&M::DELETE, ["channels", c]) => p(m, format!("/channels/{c}"), In::Pass, Out::Channel),
        (&M::GET, ["channels", c, "messages"]) => p(m, q(format!("/channels/{c}/messages")), In::Pass, Out::Messages),
        (&M::POST, ["channels", c, "messages"]) => p(m, format!("/channels/{c}/messages"), In::Message, Out::Message),
        (&M::GET, ["channels", c, "messages", id]) => p(m, format!("/channels/{c}/messages/{id}"), In::Pass, Out::Message),
        (&M::PATCH, ["channels", c, "messages", id]) => {
            p(m, format!("/channels/{c}/messages/{id}"), In::EditMessage, Out::Message)
        }
        (&M::DELETE, ["channels", c, "messages", id]) => p(m, format!("/channels/{c}/messages/{id}"), In::Pass, Out::Empty),
        (&M::POST, ["channels", c, "messages", "bulk-delete"]) => {
            p(m, format!("/channels/{c}/messages/bulk-delete"), In::Pass, Out::Empty)
        }
        (_, ["channels", c, "messages", id, "reactions", e, "@me"]) if matches!(*method, M::PUT | M::DELETE) => {
            let e = encode_segment(&shape::reaction_path(e));
            p(m, format!("/channels/{c}/messages/{id}/reactions/{e}/@me"), In::Pass, Out::Empty)
        }
        (&M::POST, ["channels", c, "typing"]) => p(m, format!("/channels/{c}/typing"), In::Pass, Out::Empty),
        (&M::GET, ["channels", c, "pins"]) => p(m, format!("/channels/{c}/pins"), In::Pass, Out::Messages),
        (_, ["channels", c, "pins", id]) if matches!(*method, M::PUT | M::DELETE) => {
            p(m, format!("/channels/{c}/pins/{id}"), In::Pass, Out::Empty)
        }
        (_, ["channels", c, "permissions", t]) if matches!(*method, M::PUT | M::DELETE) => {
            p(m, format!("/channels/{c}/permissions/{t}"), In::Pass, Out::Empty)
        }
        (&M::POST, ["channels", c, "invites"]) => p(m, format!("/channels/{c}/invites"), In::Pass, Out::Invite),
        (&M::POST, ["channels", c, "threads"]) => p(m, format!("/channels/{c}/threads"), In::Thread, Out::Channel),
        (&M::POST, ["channels", c, "messages", id, "threads"]) => Some(Plan {
            method: m,
            path: format!("/channels/{c}/threads#{id}"),
            input: In::Thread,
            out: Out::Channel,
        }),
        (&M::GET, ["channels", c, "thread-members"]) => p(m, format!("/channels/{c}/thread-members"), In::Pass, Out::ThreadMembers),
        (_, ["channels", c, "thread-members", u]) if matches!(*method, M::PUT | M::DELETE) => {
            let u = if *u == "@me" { me_id.as_str() } else { u };
            p(m, format!("/channels/{c}/thread-members/{u}"), In::Pass, Out::Empty)
        }
        // Guilds
        (&M::GET, ["guilds", g]) => p(m, format!("/servers/{g}"), In::Pass, Out::Guild),
        (&M::PATCH, ["guilds", g]) => p(m, format!("/servers/{g}"), In::Pass, Out::Guild),
        (&M::GET, ["guilds", g, "channels"]) => p(m, format!("/servers/{g}/channels"), In::Pass, Out::Channels),
        (&M::POST, ["guilds", g, "channels"]) => p(m, format!("/servers/{g}/channels"), In::Channel, Out::Channel),
        (&M::GET, ["guilds", g, "members"]) => p(m, q(format!("/servers/{g}/members")), In::Pass, Out::Members),
        (&M::DELETE, ["guilds", g, "members", u]) => p(m, format!("/servers/{g}/members/{u}"), In::Pass, Out::Empty),
        (_, ["guilds", g, "members", u, "roles", r]) if matches!(*method, M::PUT | M::DELETE) => {
            p(m, format!("/servers/{g}/members/{u}/roles/{r}"), In::Pass, Out::Empty)
        }
        (&M::GET, ["guilds", g, "roles"]) => p(m, format!("/servers/{g}/roles"), In::Pass, Out::Roles),
        (&M::POST, ["guilds", g, "roles"]) => p(m, format!("/servers/{g}/roles"), In::NewRole, Out::Role),
        (&M::PATCH, ["guilds", g, "roles", r]) => p(m, format!("/servers/{g}/roles/{r}"), In::Role, Out::Role),
        (&M::DELETE, ["guilds", g, "roles", r]) => p(m, format!("/servers/{g}/roles/{r}"), In::Pass, Out::Empty),
        (&M::GET, ["guilds", g, "bans"]) => p(m, format!("/servers/{g}/bans"), In::Pass, Out::Bans),
        (&M::PUT, ["guilds", g, "bans", u]) => p(m, format!("/servers/{g}/bans/{u}"), In::Ban, Out::Empty),
        (&M::DELETE, ["guilds", g, "bans", u]) => p(m, format!("/servers/{g}/bans/{u}"), In::Pass, Out::Empty),
        (&M::GET, ["guilds", g, "emojis"]) => p(m, format!("/servers/{g}/emojis"), In::Pass, Out::Emojis),
        (&M::PATCH, ["guilds", g, "emojis", e]) => p(m, format!("/servers/{g}/emojis/{e}"), In::Pass, Out::Emoji),
        (&M::DELETE, ["guilds", g, "emojis", e]) => p(m, format!("/servers/{g}/emojis/{e}"), In::Pass, Out::Empty),
        (&M::GET, ["guilds", g, "invites"]) => p(m, format!("/servers/{g}/invites"), In::Pass, Out::Invites),
        (&M::GET, ["invites", code]) => p(m, format!("/invites/{code}"), In::Pass, Out::Invite),
        (&M::DELETE, ["invites", code]) => p(m, format!("/invites/{code}"), In::Pass, Out::Invite),
        _ => None,
    }
}

/// Endpoints answered here rather than forwarded.
fn custom(method: &Method, s: &[&str]) -> bool {
    use Method as M;
    matches!(
        (method, s),
        (&M::GET, ["gateway"])
            | (&M::GET, ["gateway", "bot"])
            | (&M::GET, ["users", "@me", "guilds"])
            | (&M::GET, ["guilds", _, "members", _])
            | (&M::PATCH, ["guilds", _, "members", _])
            | (&M::GET, ["guilds", _, "roles", _])
            | (&M::GET, ["guilds", _, "bans", _])
            | (&M::GET, ["guilds", _, "emojis", _])
            | (&M::GET, ["channels", _, "messages", _, "reactions", _])
            | (&M::DELETE, ["channels", _, "messages", _, "reactions", _, _])
            | (&M::GET, ["guilds", _, "preview"])
            | (&M::POST, ["guilds", _, "channels"])
            | (&M::PATCH, ["channels", _])
    )
}

/// Every endpoint the layer answers, as Discord writes them, for the docs and the checker.
pub fn route_template(segs: &[String]) -> String {
    let mut out = String::new();
    let mut prev = "";
    for (i, s) in segs.iter().enumerate() {
        out.push('/');
        let is_id = !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let word = if prev == "reactions" {
            "{emoji}"
        } else if i >= 2 && matches!(segs[i - 2].as_str(), "interactions" | "webhooks") && !is_id {
            "{token}"
        } else if prev == "invites" {
            "{code}"
        } else if is_id {
            "{id}"
        } else {
            s.as_str()
        };
        out.push_str(word);
        prev = s.as_str();
    }
    if out.is_empty() {
        "/".into()
    } else {
        out
    }
}

fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode_segment(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((a * 16 + b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn discord_json(status: StatusCode, v: Value) -> Response {
    let mut r = (status, axum::Json(v)).into_response();
    add_limits(r.headers_mut());
    r
}

fn no_content() -> Response {
    let mut r = StatusCode::NO_CONTENT.into_response();
    add_limits(r.headers_mut());
    r
}

/// Phoenix doesn't rate limit per bucket like Discord; these keep libraries' limiters calm.
fn add_limits(h: &mut HeaderMap) {
    h.insert("x-ratelimit-limit", HeaderValue::from_static("50"));
    h.insert("x-ratelimit-remaining", HeaderValue::from_static("49"));
    h.insert("x-ratelimit-reset-after", HeaderValue::from_static("1"));
    h.insert("x-ratelimit-bucket", HeaderValue::from_static("phoenix"));
}

fn not_supported(route: &str) -> Response {
    discord_json(
        StatusCode::NOT_FOUND,
        json!({
            "code": 0,
            "message": format!("404: Not Found ({route} isn't available on Phoenix Connect yet. See the compatibility page in the developer portal.)"),
        }),
    )
}

/// Run a request through the Phoenix API.
async fn call(method: Method, path: &str, headers: &HeaderMap, body: Body, content_type: Option<&str>) -> (StatusCode, Bytes) {
    let Some(api) = API.get() else {
        return (StatusCode::SERVICE_UNAVAILABLE, Bytes::new());
    };
    let mut req = Request::builder().method(method).uri(path);
    for name in ["authorization", "x-audit-log-reason", "user-agent"] {
        if let Some(v) = headers.get(name) {
            req = req.header(name, v);
        }
    }
    if let Some(ct) = content_type {
        req = req.header("content-type", ct);
    }
    let Ok(req) = req.body(body) else {
        return (StatusCode::BAD_REQUEST, Bytes::new());
    };
    match api.clone().oneshot(req).await {
        Ok(res) => {
            let status = res.status();
            let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024 * 1024).await.unwrap_or_default();
            (status, bytes)
        }
        Err(e) => match e {},
    }
}

async fn call_json(method: Method, path: &str, headers: &HeaderMap, body: Option<Value>) -> (StatusCode, Value) {
    let (b, ct) = match body {
        Some(v) => (Body::from(v.to_string()), Some("application/json")),
        None => (Body::empty(), None),
    };
    let (status, bytes) = call(method, path, headers, b, ct).await;
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn bot_of(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(|h| h.strip_prefix("Bearer ").unwrap_or(h).trim().to_owned())
}

pub async fn handle(
    State(state): State<AppState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let segs: Vec<String> = uri
        .path()
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(decode_segment)
        .collect();
    let route = route_template(&segs);
    let query = uri.query().unwrap_or("").to_owned();
    let user = match bot_of(&headers) {
        Some(t) => user_for_token(&state, &t).await.ok(),
        None => None,
    };
    let s: Vec<&str> = segs.iter().map(String::as_str).collect();
    // OAuth2 access tokens: Phoenix's endpoints already answer in Discord's shape.
    if bot_of(&headers).is_some_and(|t| t.starts_with("phxo_")) {
        if let (&Method::GET, ["users", "@me"] | ["users", "@me", "guilds"] | ["oauth2", "@me"]) = (&method, s.as_slice()) {
            let (status, v) = call_json(Method::GET, &format!("/{}", s.join("/")), &headers, None).await;
            return discord_json(status, if status.is_success() { v } else { shape::error(status.as_u16(), &v, &route) });
        }
    }
    let is_custom = custom(&method, &s);
    let planned = if is_custom { None } else { plan(&method, &segs, &query, user.as_ref().map(|u| u.id)) };
    let supported = is_custom || planned.is_some();
    if let Some(u) = user.as_ref().filter(|u| u.bot) {
        super::record(&state, u.id, method.as_str(), &route, supported);
    }
    if is_custom {
        return answer_custom(&state, &method, &s, &query, &headers, user, &body, &route).await;
    }
    let Some(plan) = planned else {
        return not_supported(&format!("{} {route}", method.as_str()));
    };
    run(&state, plan, &headers, body, &route).await
}

async fn run(state: &AppState, plan: Plan, headers: &HeaderMap, body: Bytes, route: &str) -> Response {
    let content_type = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let mut path = plan.path.clone();
    let mut from_message: Option<String> = None;
    if let Some((p, id)) = path.split_once('#') {
        from_message = Some(id.to_owned());
        path = p.to_owned();
    }
    let (status, bytes) = if content_type.starts_with("multipart/form-data") && plan.input == In::Message {
        match multipart_message(&path, headers, body).await {
            Ok(v) => v,
            Err(r) => return r,
        }
    } else if content_type.starts_with("multipart/form-data") {
        // Webhooks and other multipart: forward the JSON part only.
        let v = match payload_json(headers, body).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let v = convert_input(plan.input, v, from_message.as_deref());
        call(plan.method.clone(), &path, headers, Body::from(v.to_string()), Some("application/json")).await
    } else if body.is_empty() {
        let b = (plan.input == In::Ban).then(|| json!({}));
        match b {
            Some(v) => call(plan.method.clone(), &path, headers, Body::from(v.to_string()), Some("application/json")).await,
            None => call(plan.method.clone(), &path, headers, Body::empty(), None).await,
        }
    } else {
        let v: Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => return discord_json(StatusCode::BAD_REQUEST, json!({ "code": 50109, "message": "The request body contains invalid JSON." })),
        };
        let v = convert_input(plan.input, v, from_message.as_deref());
        call(plan.method.clone(), &path, headers, Body::from(v.to_string()), Some("application/json")).await
    };
    finish(state, status, &bytes, plan.out, route).await
}

async fn finish(state: &AppState, status: StatusCode, bytes: &[u8], out: Out, route: &str) -> Response {
    let mut v: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    if !status.is_success() {
        return discord_json(status, shape::error(status.as_u16(), &v, route));
    }
    if out == Out::Empty || status == StatusCode::NO_CONTENT {
        return no_content();
    }
    convert_output(state, out, &mut v).await;
    discord_json(status, v)
}

async fn convert_output(state: &AppState, out: Out, v: &mut Value) {
    let each = |v: &mut Value, f: &dyn Fn(&mut Value)| {
        if let Value::Array(items) = v {
            items.iter_mut().for_each(f);
        }
    };
    match out {
        Out::Raw | Out::Empty => shape::rename_server_ids(v),
        Out::Message => shape::message(state, v).await,
        Out::Messages => {
            if let Value::Array(items) = v {
                // Discord lists newest first.
                items.reverse();
                for m in items.iter_mut() {
                    shape::message(state, m).await;
                }
            }
        }
        Out::Channel => shape::channel(state, v),
        Out::Channels => each(v, &|c| shape::channel(state, c)),
        Out::Guild => shape::guild_rest(state, v).await,
        Out::Role => shape::role(v),
        Out::Roles => each(v, &shape::role),
        Out::Members => each(v, &|m| {
            shape::member(state, m);
            if let Some(map) = m.as_object_mut() {
                map.remove("guild_id");
            }
        }),
        Out::User => shape::user(state, v),
        Out::Bans => each(v, &|b| {
            shape::rename_server_ids(b);
            if let Some(u) = b.get_mut("user") {
                shape::user(state, u);
            }
            if b.get("reason").is_none() {
                b["reason"] = Value::Null;
            }
        }),
        Out::Emoji => shape::emoji(state, v),
        Out::Emojis => each(v, &|e| shape::emoji(state, e)),
        Out::App => shape::application(state, v),
        Out::Webhook => webhook(state, v),
        Out::Webhooks => each(v, &|w| webhook(state, w)),
        Out::Invite => invite(state, v),
        Out::Invites => each(v, &|i| invite(state, i)),
        Out::ThreadMembers => each(v, &|t| {
            shape::rename_server_ids(t);
            if let Some(map) = t.as_object_mut() {
                if let Some(c) = map.remove("channel_id") {
                    map.insert("id".into(), c);
                }
                map.entry("flags").or_insert(json!(0));
            }
        }),
    }
}

fn webhook(state: &AppState, v: &mut Value) {
    shape::rename_server_ids(v);
    if let Some(u) = v.get_mut("user") {
        shape::user(state, u);
    }
    if let Some(map) = v.as_object_mut() {
        map.entry("type").or_insert(json!(1));
        map.entry("avatar").or_insert(Value::Null);
        map.entry("application_id").or_insert(Value::Null);
    }
}

fn invite(state: &AppState, v: &mut Value) {
    shape::rename_server_ids(v);
    let Some(map) = v.as_object_mut() else { return };
    if let Some(s) = map.remove("server") {
        let mut g = s;
        shape::guild_base(&mut g);
        map.insert("guild".into(), g);
    }
    if let Some(c) = map.get_mut("channel") {
        shape::channel(state, c);
    }
    if let Some(u) = map.remove("creator").or_else(|| map.remove("inviter")) {
        let mut u = u;
        shape::user(state, &mut u);
        map.insert("inviter".into(), u);
    }
    map.entry("type").or_insert(json!(0));
}

/// An id sent as a string or a number (discord.py sends numbers).
fn sid(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => n.as_u64().map(|n| n.to_string()),
        _ => None,
    }
}

fn sids(v: &Value) -> Vec<Value> {
    v.as_array().map(|a| a.iter().filter_map(sid).map(Value::String).collect()).unwrap_or_default()
}

fn convert_input(kind: In, mut v: Value, from_message: Option<&str>) -> Value {
    match kind {
        In::Pass => {
            // Bulk delete: ids may be numbers.
            if v.get("messages").is_some_and(Value::is_array) {
                v["messages"] = json!(sids(&v["messages"]));
            }
            v
        }
        In::Message | In::EditMessage => {
            let mut out = json!({});
            if let Some(c) = v.get("content").filter(|c| !c.is_null()) {
                out["content"] = c.clone();
            } else if kind == In::Message {
                out["content"] = json!("");
            }
            for k in ["embeds", "components"] {
                if let Some(x) = v.get(k).filter(|x| !x.is_null()) {
                    out[k] = x.clone();
                }
            }
            if v.get("sticker_ids").is_some_and(Value::is_array) {
                out["sticker_ids"] = json!(sids(&v["sticker_ids"]));
            }
            if let Some(embed) = v.get("embed").filter(|e| e.is_object()) {
                out["embeds"] = json!([embed]);
            }
            if kind == In::Message {
                if let Some(n) = v.get("nonce").filter(|n| !n.is_null()) {
                    out["nonce"] = json!(n.as_str().map(str::to_owned).unwrap_or_else(|| n.to_string()));
                }
                let reference = &v["message_reference"];
                if let Some(mid) = sid(&reference["message_id"]) {
                    if reference["type"].as_u64() == Some(1) {
                        out["forward"] = json!({ "channel_id": sid(&reference["channel_id"]), "message_id": mid });
                    } else {
                        out["reply_to_id"] = json!(mid);
                    }
                }
                if let Some(r) = v["allowed_mentions"]["replied_user"].as_bool() {
                    out["mention_reply"] = json!(r);
                }
                if let Some(p) = v.get("poll").filter(|p| p.is_object()) {
                    out["poll"] = shape::poll_input(p);
                }
                let flags = v["flags"].as_u64().unwrap_or(0) & 8192;
                if flags != 0 {
                    out["flags"] = json!(flags);
                }
                if let Some(ids) = v.get("attachment_ids") {
                    out["attachment_ids"] = ids.clone();
                }
            }
            out
        }
        In::Channel => {
            if let Some(map) = v.as_object_mut() {
                if let Some(r) = map.remove("rate_limit_per_user") {
                    map.insert("slowmode_seconds".into(), r);
                }
                if let Some(p) = map.get("parent_id").and_then(sid) {
                    map.insert("parent_id".into(), json!(p));
                }
                if let Some(t) = map.get("applied_tags").filter(|t| t.is_array()).map(sids) {
                    map.insert("applied_tags".into(), json!(t));
                }
                if let Some(r) = map.remove("auto_archive_duration") {
                    map.insert("auto_archive_minutes".into(), r);
                }
                if let Some(r) = map.remove("default_sort_order") {
                    map.insert("default_sort".into(), r);
                }
                if let Some(Value::Array(ows)) = map.get_mut("permission_overwrites") {
                    for o in ows {
                        if let Some(id) = sid(&o["id"]) {
                            o["id"] = json!(id);
                        }
                        for k in ["allow", "deny"] {
                            if let Some(Value::Number(n)) = o.get(k).cloned() {
                                o[k] = json!(n.to_string());
                            }
                        }
                    }
                }
            }
            v
        }
        In::Role | In::NewRole => {
            // Discord puts new roles at the bottom, just above @everyone.
            if kind == In::NewRole && v.get("position").is_none_or(Value::is_null) {
                v["position"] = json!(1);
            }
            if let Some(Value::Number(n)) = v.get("permissions").cloned() {
                v["permissions"] = json!(n.to_string());
            }
            if let Some(c) = v["colors"]["primary_color"].as_u64() {
                v["color"] = json!(c);
            }
            v
        }
        In::Ban => {
            if let Some(days) = v.get("delete_message_days").and_then(Value::as_u64) {
                v["delete_message_seconds"] = json!(days * 86_400);
            }
            v
        }
        In::Dm => json!({ "recipient_ids": [sid(&v["recipient_id"])] }),
        In::Thread => {
            let mut out = json!({ "name": v["name"] });
            if let Some(t) = v.get("type").filter(|t| !t.is_null()) {
                out["type"] = t.clone();
            }
            if let Some(a) = v.get("auto_archive_duration").filter(|t| !t.is_null()) {
                out["auto_archive_minutes"] = a.clone();
            }
            if let Some(tags) = v.get("applied_tags") {
                out["applied_tags"] = json!(sids(tags));
            }
            if let Some(mid) = from_message {
                out["message_id"] = json!(mid);
            }
            if let Some(msg) = v.get("message").filter(|m| m.is_object()) {
                out["message"] = convert_input(In::Message, msg.clone(), None);
            }
            out
        }
        In::Me => {
            let mut out = json!({});
            if let Some(g) = v.get("global_name") {
                out["display_name"] = g.clone();
            }
            out
        }
    }
}

/// The `payload_json` part of a multipart body (or the JSON fields sent as parts).
async fn payload_json(headers: &HeaderMap, body: Bytes) -> Result<Value, Response> {
    let (v, _) = read_multipart(headers, body).await?;
    Ok(v)
}

type FilePart = (String, String, Bytes);

async fn read_multipart(headers: &HeaderMap, body: Bytes) -> Result<(Value, Vec<FilePart>), Response> {
    let mut req = Request::builder().method("POST").uri("/");
    if let Some(ct) = headers.get("content-type") {
        req = req.header("content-type", ct);
    }
    let req = req.body(Body::from(body)).map_err(|_| bad_form())?;
    let mut form = Multipart::from_request(req, &()).await.map_err(|_| bad_form())?;
    let mut payload = json!({});
    let mut files = Vec::new();
    while let Ok(Some(field)) = form.next_field().await {
        let name = field.name().unwrap_or_default().to_owned();
        let filename = field.file_name().map(str::to_owned);
        let ctype = field.content_type().unwrap_or("application/octet-stream").to_owned();
        let data = field.bytes().await.map_err(|_| bad_form())?;
        if name == "payload_json" {
            payload = serde_json::from_slice(&data).map_err(|_| bad_form())?;
        } else if let Some(filename) = filename {
            files.push((filename, ctype, data));
        } else if !name.is_empty() {
            payload[name] = json!(String::from_utf8_lossy(&data));
        }
    }
    Ok((payload, files))
}

fn bad_form() -> Response {
    discord_json(StatusCode::BAD_REQUEST, json!({ "code": 50035, "message": "Invalid Form Body" }))
}

/// Discord sends files with the message; Phoenix uploads them first and sends their ids.
async fn multipart_message(path: &str, headers: &HeaderMap, body: Bytes) -> Result<(StatusCode, Bytes), Response> {
    let (payload, files) = read_multipart(headers, body).await?;
    let descriptions: Vec<Option<String>> = payload["attachments"]
        .as_array()
        .map(|a| a.iter().map(|x| x["description"].as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let mut ids = Vec::new();
    for (i, (filename, ctype, data)) in files.into_iter().enumerate() {
        let boundary = format!("phoenix{}", rand::random::<u64>());
        let mut b: Vec<u8> = Vec::new();
        let safe_name = filename.replace(['"', '\r', '\n'], "_");
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: {ctype}\r\n\r\n").as_bytes());
        b.extend_from_slice(&data);
        b.extend_from_slice(b"\r\n");
        if let Some(Some(d)) = descriptions.get(i) {
            b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"description\"\r\n\r\n{d}\r\n").as_bytes());
        }
        b.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        let ct = format!("multipart/form-data; boundary={boundary}");
        let upload_path = path.replace("/messages", "/attachments");
        let (status, bytes) = call(Method::POST, &upload_path, headers, Body::from(b), Some(&ct)).await;
        if !status.is_success() {
            return Ok((status, bytes));
        }
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if let Some(id) = v["id"].as_str() {
            ids.push(json!(id));
        }
    }
    let mut msg = convert_input(In::Message, payload, None);
    msg["attachment_ids"] = json!(ids);
    Ok(call(Method::POST, path, headers, Body::from(msg.to_string()), Some("application/json")).await)
}

#[allow(clippy::too_many_arguments)]
async fn answer_custom(
    state: &AppState,
    method: &Method,
    s: &[&str],
    query: &str,
    headers: &HeaderMap,
    user: Option<AuthUser>,
    body: &Bytes,
    route: &str,
) -> Response {
    use Method as M;
    let gateway_url = || super::gateway_url(state);
    if let (&M::GET, ["gateway"]) = (method, s) {
        return discord_json(StatusCode::OK, json!({ "url": gateway_url() }));
    }
    let Some(user) = user else {
        return discord_json(StatusCode::UNAUTHORIZED, json!({ "code": 0, "message": "401: Unauthorized" }));
    };
    let q: Vec<(String, String)> = url_pairs(query);
    let get_q = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone());
    let fail = |status: StatusCode, msg: &str| discord_json(status, shape::error(status.as_u16(), &json!({ "message": msg }), route));
    match (method, s) {
        (&M::GET, ["gateway", "bot"]) => discord_json(StatusCode::OK, json!({
            "url": gateway_url(),
            "shards": 1,
            "session_start_limit": { "total": 1000, "remaining": 1000, "reset_after": 86_400_000, "max_concurrency": 1 },
        })),
        (&M::GET, ["users", "@me", "guilds"]) => {
            let (status, v) = call_json(M::GET, "/users/@me/servers", headers, None).await;
            if !status.is_success() {
                return discord_json(status, shape::error(status.as_u16(), &v, route));
            }
            let mut out = Vec::new();
            for g in v.as_array().cloned().unwrap_or_default() {
                let Some(sid) = g["id"].as_str().and_then(crate::ids::parse) else { continue };
                let p = perms::server_perms(&state.db, sid, user.id).await.ok().flatten().unwrap_or(0);
                out.push(json!({
                    "id": g["id"], "name": g["name"], "icon": null, "icon_url": g["icon_url"],
                    "owner": g["owner_id"].as_str() == Some(&user.id.to_string()),
                    "permissions": p.to_string(), "features": [],
                }));
            }
            discord_json(StatusCode::OK, json!(out))
        }
        (&M::GET, ["guilds", g, "preview"]) => {
            let (status, mut v) = call_json(M::GET, &format!("/servers/{g}"), headers, None).await;
            if !status.is_success() {
                return discord_json(status, shape::error(status.as_u16(), &v, route));
            }
            shape::guild_rest(state, &mut v).await;
            discord_json(StatusCode::OK, v)
        }
        (&M::GET, ["guilds", g, "members", "search"]) => {
            let Some(sid) = crate::ids::parse(g) else { return fail(StatusCode::NOT_FOUND, "Server not found.") };
            if perms::server_perms(&state.db, sid, user.id).await.ok().flatten().is_none() {
                return fail(StatusCode::NOT_FOUND, "Server not found.");
            }
            let needle = get_q("query").unwrap_or_default().to_lowercase();
            let limit: u32 = get_q("limit").and_then(|l| l.parse().ok()).unwrap_or(1).clamp(1, 1000);
            let like = format!("{}%", needle.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let ids: Vec<(u64,)> = sqlx::query_as(
                "SELECT m.user_id FROM members m JOIN users u ON u.id = m.user_id WHERE m.server_id = ? \
                 AND (LOWER(u.username) LIKE ? OR LOWER(COALESCE(u.display_name, '')) LIKE ? OR LOWER(COALESCE(m.nickname, '')) LIKE ?) \
                 ORDER BY m.user_id LIMIT ?",
            )
            .bind(sid).bind(&like).bind(&like).bind(&like).bind(limit)
            .fetch_all(&state.db).await.unwrap_or_default();
            let mut out = Vec::new();
            for (uid,) in ids {
                if let Ok(Some(m)) = crate::models::load_member(&state.db, sid, uid).await {
                    let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
                    shape::member(state, &mut v);
                    out.push(v);
                }
            }
            discord_json(StatusCode::OK, json!(out))
        }
        (&M::GET, ["guilds", g, "members", u]) => {
            let Some(sid) = crate::ids::parse(g) else { return fail(StatusCode::NOT_FOUND, "Server not found.") };
            let uid = if *u == "@me" { Some(user.id) } else { crate::ids::parse(u) };
            if perms::server_perms(&state.db, sid, user.id).await.ok().flatten().is_none() {
                return fail(StatusCode::NOT_FOUND, "Server not found.");
            }
            match uid {
                Some(uid) => match crate::models::load_member(&state.db, sid, uid).await {
                    Ok(Some(m)) => {
                        let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
                        shape::member(state, &mut v);
                        discord_json(StatusCode::OK, v)
                    }
                    _ => fail(StatusCode::NOT_FOUND, "Member not found."),
                },
                None => fail(StatusCode::NOT_FOUND, "Member not found."),
            }
        }
        (&M::PATCH, ["guilds", g, "members", u]) => {
            let v: Value = serde_json::from_slice(body).unwrap_or(json!({}));
            let target = if *u == "@me" { user.id.to_string() } else { u.to_string() };
            if let Some(nick) = v.get("nick") {
                let (status, e) = call_json(M::PATCH, &format!("/servers/{g}/members/{target}"), headers, Some(json!({ "nickname": nick }))).await;
                if !status.is_success() {
                    return discord_json(status, shape::error(status.as_u16(), &e, route));
                }
            }
            if let Some(until) = v.get("communication_disabled_until") {
                let seconds = until
                    .as_str()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| (t.timestamp() - chrono::Utc::now().timestamp()).max(1) as u64)
                    .unwrap_or(0);
                let (status, e) = call_json(M::PUT, &format!("/servers/{g}/members/{target}/timeout"), headers, Some(json!({ "seconds": seconds }))).await;
                if !status.is_success() {
                    return discord_json(status, shape::error(status.as_u16(), &e, route));
                }
            }
            if let Some(Value::Array(want)) = v.get("roles") {
                let (Some(sid), Some(uid)) = (crate::ids::parse(g), crate::ids::parse(&target)) else {
                    return fail(StatusCode::NOT_FOUND, "Member not found.");
                };
                let have: Vec<String> = match crate::models::load_member(&state.db, sid, uid).await {
                    Ok(Some(m)) => m.roles,
                    _ => return fail(StatusCode::NOT_FOUND, "Member not found."),
                };
                let want: Vec<String> = want.iter().filter_map(crate::discord::rest::sid).collect();
                for r in want.iter().filter(|r| !have.contains(r) && r.as_str() != *g) {
                    let (status, e) = call_json(M::PUT, &format!("/servers/{g}/members/{target}/roles/{r}"), headers, None).await;
                    if !status.is_success() {
                        return discord_json(status, shape::error(status.as_u16(), &e, route));
                    }
                }
                for r in have.iter().filter(|r| !want.contains(r) && r.as_str() != *g) {
                    let (status, e) = call_json(M::DELETE, &format!("/servers/{g}/members/{target}/roles/{r}"), headers, None).await;
                    if !status.is_success() {
                        return discord_json(status, shape::error(status.as_u16(), &e, route));
                    }
                }
            }
            let (Some(sid), Some(uid)) = (crate::ids::parse(g), crate::ids::parse(&target)) else {
                return fail(StatusCode::NOT_FOUND, "Member not found.");
            };
            match crate::models::load_member(&state.db, sid, uid).await {
                Ok(Some(m)) => {
                    let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
                    shape::member(state, &mut v);
                    discord_json(StatusCode::OK, v)
                }
                _ => fail(StatusCode::NOT_FOUND, "Member not found."),
            }
        }
        (&M::GET, ["guilds", g, "roles", r]) | (&M::GET, ["guilds", g, "bans", r]) | (&M::GET, ["guilds", g, "emojis", r]) => {
            let kind = s[2];
            let path = format!("/servers/{g}/{kind}");
            let (status, v) = call_json(M::GET, &path, headers, None).await;
            if !status.is_success() {
                return discord_json(status, shape::error(status.as_u16(), &v, route));
            }
            let found = v.as_array().and_then(|a| {
                a.iter()
                    .find(|x| x["id"].as_str() == Some(r) || x["user"]["id"].as_str() == Some(r))
                    .cloned()
            });
            match found {
                Some(mut x) => {
                    match kind {
                        "roles" => shape::role(&mut x),
                        "emojis" => shape::emoji(state, &mut x),
                        _ => {
                            if let Some(u) = x.get_mut("user") {
                                shape::user(state, u);
                            }
                        }
                    }
                    discord_json(StatusCode::OK, x)
                }
                None => fail(StatusCode::NOT_FOUND, "Not found."),
            }
        }
        (&M::GET, ["channels", c, "messages", m, "reactions", e]) => {
            let (Some(cid), Some(mid)) = (crate::ids::parse(c), crate::ids::parse(m)) else {
                return fail(StatusCode::NOT_FOUND, "Message not found.");
            };
            let p = perms::channel_perms(&state.db, cid, user.id).await.unwrap_or(0);
            if p & perms::VIEW_CHANNEL == 0 || p & perms::READ_MESSAGE_HISTORY == 0 {
                return fail(StatusCode::NOT_FOUND, "Message not found.");
            }
            let in_channel: Option<(u64,)> = sqlx::query_as("SELECT id FROM messages WHERE id = ? AND channel_id = ?")
                .bind(mid).bind(cid).fetch_optional(&state.db).await.ok().flatten();
            if in_channel.is_none() {
                return fail(StatusCode::NOT_FOUND, "Message not found.");
            }
            let emoji = shape::reaction_path(e);
            let limit: u32 = get_q("limit").and_then(|l| l.parse().ok()).unwrap_or(25).clamp(1, 100);
            let after: u64 = get_q("after").and_then(|a| a.parse().ok()).unwrap_or(0);
            let ids: Vec<(u64,)> = sqlx::query_as(
                "SELECT user_id FROM reactions WHERE message_id = ? AND emoji = ? AND user_id > ? ORDER BY user_id LIMIT ?",
            )
            .bind(mid).bind(&emoji).bind(after).bind(limit)
            .fetch_all(&state.db).await.unwrap_or_default();
            let ids: Vec<String> = ids.into_iter().map(|i| i.0.to_string()).collect();
            let users = shape::users_by_id(state, &ids).await;
            discord_json(StatusCode::OK, json!(ids.iter().filter_map(|i| users.get(i).cloned()).collect::<Vec<_>>()))
        }
        (&M::DELETE, ["channels", c, "messages", m, "reactions", e, u]) => {
            if *u == "@me" {
                let e = encode_segment(&shape::reaction_path(e));
                let (status, v) = call_json(M::DELETE, &format!("/channels/{c}/messages/{m}/reactions/{e}/@me"), headers, None).await;
                return if status.is_success() { no_content() } else { discord_json(status, shape::error(status.as_u16(), &v, route)) };
            }
            let (Some(cid), Some(mid), Some(uid)) = (crate::ids::parse(c), crate::ids::parse(m), crate::ids::parse(u)) else {
                return fail(StatusCode::NOT_FOUND, "Message not found.");
            };
            let p = perms::channel_perms(&state.db, cid, user.id).await.unwrap_or(0);
            if p & perms::VIEW_CHANNEL == 0 {
                return fail(StatusCode::NOT_FOUND, "Message not found.");
            }
            if p & perms::MANAGE_MESSAGES == 0 {
                return fail(StatusCode::FORBIDDEN, "You need Manage Messages to remove other people's reactions.");
            }
            let emoji = shape::reaction_path(e);
            let done = sqlx::query(
                "DELETE r FROM reactions r JOIN messages m ON m.id = r.message_id WHERE r.message_id = ? AND m.channel_id = ? AND r.user_id = ? AND r.emoji = ?",
            )
            .bind(mid).bind(cid).bind(uid).bind(&emoji)
            .execute(&state.db).await.map(|r| r.rows_affected()).unwrap_or(0);
            if done > 0 {
                if let Ok(Some(ch)) = crate::models::load_channel(&state.db, cid).await {
                    if let Ok(target) = crate::routes::channels::target_for(state, &ch).await {
                        state.gateway.dispatch(target, "REACTION_REMOVE", json!({
                            "message_id": mid.to_string(), "channel_id": cid.to_string(),
                            "server_id": ch.server_id.map(|s| s.to_string()),
                            "user_id": uid.to_string(), "emoji": emoji,
                        }));
                    }
                }
            }
            no_content()
        }
        (&M::POST, ["guilds", g, "channels"]) | (&M::PATCH, ["channels", g]) => {
            let creating = *method == M::POST;
            let v: Value = serde_json::from_slice(body).unwrap_or(json!({}));
            let v = convert_input(In::Channel, v, None);
            let path = if creating { format!("/servers/{g}/channels") } else { format!("/channels/{g}") };
            let (status, mut ch) = call_json(method.clone(), &path, headers, Some(v.clone())).await;
            if !status.is_success() {
                return discord_json(status, shape::error(status.as_u16(), &ch, route));
            }
            let Some(cid) = ch["id"].as_str().map(str::to_owned) else {
                return discord_json(status, ch);
            };
            // Phoenix sets slowmode and permissions separately from creating a channel.
            let mut changed = false;
            if creating && v.get("slowmode_seconds").is_some_and(|s| !s.is_null()) {
                let (st, e) = call_json(M::PATCH, &format!("/channels/{cid}"), headers, Some(json!({ "slowmode_seconds": v["slowmode_seconds"] }))).await;
                if !st.is_success() {
                    return discord_json(st, shape::error(st.as_u16(), &e, route));
                }
                changed = true;
            }
            if let Some(Value::Array(ows)) = v.get("permission_overwrites") {
                let keep: Vec<String> = ows.iter().filter_map(|o| o["id"].as_str().map(str::to_owned)).collect();
                // (convert_input already turned numeric ids into strings.)
                if !creating {
                    for old in ch["permission_overwrites"].as_array().cloned().unwrap_or_default() {
                        if let Some(id) = old["id"].as_str().filter(|id| !keep.iter().any(|k| k == id)) {
                            let _ = call_json(M::DELETE, &format!("/channels/{cid}/permissions/{id}"), headers, None).await;
                        }
                    }
                }
                for o in ows {
                    let Some(id) = o["id"].as_str() else { continue };
                    let kind = match &o["type"] { Value::String(t) if t == "member" || t == "1" => 1, Value::Number(n) => n.as_u64().unwrap_or(0), _ => 0 };
                    let body = json!({ "type": kind, "allow": o["allow"].as_str().unwrap_or("0"), "deny": o["deny"].as_str().unwrap_or("0") });
                    let (st, e) = call_json(M::PUT, &format!("/channels/{cid}/permissions/{id}"), headers, Some(body)).await;
                    if !st.is_success() {
                        return discord_json(st, shape::error(st.as_u16(), &e, route));
                    }
                }
                changed = true;
            }
            if changed {
                let (st, fresh) = call_json(M::GET, &format!("/channels/{cid}"), headers, None).await;
                if st.is_success() {
                    ch = fresh;
                }
            }
            shape::channel(state, &mut ch);
            discord_json(if creating { StatusCode::CREATED } else { StatusCode::OK }, ch)
        }
        _ => not_supported(route),
    }
}

fn url_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (a, b) = p.split_once('=').unwrap_or((p, ""));
            (decode_segment(a), decode_segment(&b.replace('+', " ")))
        })
        .collect()
}

/// Every route the layer answers, for the docs page and the checker.
pub const SUPPORTED: &[&str] = &[
    "GET /gateway", "GET /gateway/bot",
    "GET /users/@me", "PATCH /users/@me", "GET /users/{id}", "GET /users/@me/guilds", "DELETE /users/@me/guilds/{id}", "POST /users/@me/channels",
    "GET /applications/@me", "PATCH /applications/@me", "GET /oauth2/applications/@me", "GET /applications/{id}",
    "GET /applications/{id}/commands", "POST /applications/{id}/commands", "PUT /applications/{id}/commands",
    "GET /applications/{id}/commands/{id}", "PATCH /applications/{id}/commands/{id}", "DELETE /applications/{id}/commands/{id}",
    "GET /applications/{id}/guilds/{id}/commands", "POST /applications/{id}/guilds/{id}/commands", "PUT /applications/{id}/guilds/{id}/commands",
    "GET /applications/{id}/guilds/{id}/commands/{id}", "PATCH /applications/{id}/guilds/{id}/commands/{id}", "DELETE /applications/{id}/guilds/{id}/commands/{id}",
    "POST /interactions/{id}/{token}/callback",
    "POST /webhooks/{id}/{token}", "GET /webhooks/{id}/{token}", "GET /webhooks/{id}/{token}/messages/{id}", "PATCH /webhooks/{id}/{token}/messages/{id}", "DELETE /webhooks/{id}/{token}/messages/{id}",
    "GET /webhooks/{id}", "PATCH /webhooks/{id}", "DELETE /webhooks/{id}", "GET /channels/{id}/webhooks", "POST /channels/{id}/webhooks", "GET /guilds/{id}/webhooks",
    "GET /channels/{id}", "PATCH /channels/{id}", "DELETE /channels/{id}",
    "GET /channels/{id}/messages", "POST /channels/{id}/messages", "GET /channels/{id}/messages/{id}", "PATCH /channels/{id}/messages/{id}", "DELETE /channels/{id}/messages/{id}",
    "POST /channels/{id}/messages/bulk-delete",
    "PUT /channels/{id}/messages/{id}/reactions/{emoji}/@me", "DELETE /channels/{id}/messages/{id}/reactions/{emoji}/@me",
    "GET /channels/{id}/messages/{id}/reactions/{emoji}", "DELETE /channels/{id}/messages/{id}/reactions/{emoji}/{id}",
    "POST /channels/{id}/typing", "GET /channels/{id}/pins", "PUT /channels/{id}/pins/{id}", "DELETE /channels/{id}/pins/{id}",
    "PUT /channels/{id}/permissions/{id}", "DELETE /channels/{id}/permissions/{id}", "POST /channels/{id}/invites",
    "POST /channels/{id}/threads", "POST /channels/{id}/messages/{id}/threads", "GET /channels/{id}/thread-members",
    "PUT /channels/{id}/thread-members/@me", "DELETE /channels/{id}/thread-members/@me", "PUT /channels/{id}/thread-members/{id}", "DELETE /channels/{id}/thread-members/{id}",
    "GET /guilds/{id}", "PATCH /guilds/{id}", "GET /guilds/{id}/preview", "GET /guilds/{id}/channels", "POST /guilds/{id}/channels",
    "GET /guilds/{id}/members", "GET /guilds/{id}/members/search", "GET /guilds/{id}/members/{id}", "PATCH /guilds/{id}/members/{id}", "DELETE /guilds/{id}/members/{id}",
    "PUT /guilds/{id}/members/{id}/roles/{id}", "DELETE /guilds/{id}/members/{id}/roles/{id}",
    "GET /guilds/{id}/roles", "POST /guilds/{id}/roles", "GET /guilds/{id}/roles/{id}", "PATCH /guilds/{id}/roles/{id}", "DELETE /guilds/{id}/roles/{id}",
    "GET /guilds/{id}/bans", "GET /guilds/{id}/bans/{id}", "PUT /guilds/{id}/bans/{id}", "DELETE /guilds/{id}/bans/{id}",
    "GET /guilds/{id}/emojis", "GET /guilds/{id}/emojis/{id}", "PATCH /guilds/{id}/emojis/{id}", "DELETE /guilds/{id}/emojis/{id}",
    "GET /guilds/{id}/invites", "GET /invites/{code}", "DELETE /invites/{code}",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(p: &str) -> Vec<String> {
        p.trim_matches('/').split('/').map(str::to_owned).collect()
    }

    #[test]
    fn templates() {
        assert_eq!(route_template(&segs("/channels/123/messages/456")), "/channels/{id}/messages/{id}");
        assert_eq!(route_template(&segs("/webhooks/1/abc.def/messages/@original")), "/webhooks/{id}/{token}/messages/@original");
        assert_eq!(route_template(&segs("/interactions/1/tok/callback")), "/interactions/{id}/{token}/callback");
        assert_eq!(route_template(&segs("/channels/1/messages/2/reactions/👍/@me")), "/channels/{id}/messages/{id}/reactions/{emoji}/@me");
        assert_eq!(route_template(&segs("/invites/abc")), "/invites/{code}");
        assert_eq!(route_template(&segs("/users/@me")), "/users/@me");
    }

    #[test]
    fn every_supported_route_is_planned() {
        for r in SUPPORTED {
            let (m, path) = r.split_once(' ').unwrap();
            let method = Method::from_bytes(m.as_bytes()).unwrap();
            let concrete = path
                .replace("{id}", "123")
                .replace("{token}", "tok")
                .replace("{emoji}", "x")
                .replace("{code}", "abc");
            let s = segs(&concrete);
            let refs: Vec<&str> = s.iter().map(String::as_str).collect();
            assert!(custom(&method, &refs) || plan(&method, &s, "", Some(1)).is_some(), "{r} has no plan");
        }
    }

    #[test]
    fn message_input() {
        let v = convert_input(
            In::Message,
            json!({ "content": "hi", "message_reference": { "message_id": "5" }, "allowed_mentions": { "replied_user": false }, "nonce": 42, "tts": true }),
            None,
        );
        assert_eq!(v, json!({ "content": "hi", "reply_to_id": "5", "mention_reply": false, "nonce": "42" }));
    }

    #[test]
    fn decoding() {
        assert_eq!(decode_segment("%F0%9F%91%8D"), "👍");
        assert_eq!(encode_segment("party:1"), "party:1");
    }
}
