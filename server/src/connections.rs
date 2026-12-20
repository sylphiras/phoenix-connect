//! Connected accounts: link GitHub, Twitch, Spotify, Reddit, YouTube or Steam to your profile.
//!
//! Each service is turned on by the server operator with an OAuth app of their own
//! (`[connections.<type>]` in phoenix.toml, see docs/connections.md). Linking proves you own the
//! account: Phoenix sends you to the service, and the service sends you back with a code that
//! Phoenix exchanges for your account id and name. Steam uses OpenID instead of OAuth.
//!
//! Spotify also shows what you're listening to as your activity while you're online.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::sign;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

struct Provider {
    kind: &'static str,
    name: &'static str,
    authorize: &'static str,
    token: &'static str,
    scope: &'static str,
    /// Keep tokens after linking (to read activity).
    keep_tokens: bool,
}

const PROVIDERS: &[Provider] = &[
    Provider {
        kind: "github",
        name: "GitHub",
        authorize: "https://github.com/login/oauth/authorize",
        token: "https://github.com/login/oauth/access_token",
        scope: "read:user",
        keep_tokens: false,
    },
    Provider {
        kind: "twitch",
        name: "Twitch",
        authorize: "https://id.twitch.tv/oauth2/authorize",
        token: "https://id.twitch.tv/oauth2/token",
        scope: "",
        keep_tokens: false,
    },
    Provider {
        kind: "spotify",
        name: "Spotify",
        authorize: "https://accounts.spotify.com/authorize",
        token: "https://accounts.spotify.com/api/token",
        scope: "user-read-currently-playing user-read-playback-state",
        keep_tokens: true,
    },
    Provider {
        kind: "reddit",
        name: "Reddit",
        authorize: "https://www.reddit.com/api/v1/authorize",
        token: "https://www.reddit.com/api/v1/access_token",
        scope: "identity",
        keep_tokens: false,
    },
    Provider {
        kind: "youtube",
        name: "YouTube",
        authorize: "https://accounts.google.com/o/oauth2/v2/auth",
        token: "https://oauth2.googleapis.com/token",
        scope: "https://www.googleapis.com/auth/youtube.readonly",
        keep_tokens: false,
    },
];

const STEAM_OPENID: &str = "https://steamcommunity.com/openid/login";

fn provider(kind: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.kind == kind)
}

fn configured(state: &AppState, kind: &str) -> bool {
    let Some(c) = state.cfg.connections.get(kind) else {
        return false;
    };
    if kind == "steam" {
        return c.enabled || !c.api_key.is_empty();
    }
    provider(kind).is_some() && !c.client_id.is_empty() && !c.client_secret.is_empty()
}

fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent(concat!("PhoenixConnect/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client")
    })
}

fn public_url(state: &AppState) -> String {
    state.cfg.server.public_url.trim_end_matches('/').to_owned()
}

fn redirect_uri(state: &AppState, kind: &str) -> String {
    format!("{}/api/v1/connections/{kind}/callback", public_url(state))
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A signed, short-lived token that says which user started linking.
fn make_state(state: &AppState, kind: &str, user_id: u64) -> String {
    let exp = chrono::Utc::now().timestamp() + 600;
    let payload = format!("{user_id}.{exp}.{}", rand::random::<u32>());
    let sig = sign::sign(&state.secret, &format!("conn:{kind}:{payload}"));
    format!("{payload}.{sig}")
}

fn check_state(state: &AppState, kind: &str, s: &str) -> Option<u64> {
    let (payload, sig) = s.rsplit_once('.')?;
    if !sign::verify(&state.secret, &format!("conn:{kind}:{payload}"), sig) {
        return None;
    }
    let mut parts = payload.split('.');
    let user_id: u64 = parts.next()?.parse().ok()?;
    let exp: i64 = parts.next()?.parse().ok()?;
    (exp >= chrono::Utc::now().timestamp()).then_some(user_id)
}

/// Services this server lets people link.
pub async fn providers(State(state): State<AppState>) -> Json<Value> {
    let mut list: Vec<Value> = PROVIDERS
        .iter()
        .filter(|p| configured(&state, p.kind))
        .map(|p| json!({ "type": p.kind, "name": p.name }))
        .collect();
    if configured(&state, "steam") {
        list.push(json!({ "type": "steam", "name": "Steam" }));
    }
    Json(json!(list))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: u64,
    #[sqlx(rename = "type")]
    kind: String,
    account_id: String,
    name: String,
    url: Option<String>,
    visibility: u8,
    show_activity: bool,
}

const COLS: &str = "id, type, account_id, name, url, visibility, show_activity";

fn row_json(r: &Row, mine: bool) -> Value {
    let mut v = json!({
        "type": r.kind,
        "id": r.account_id,
        "name": r.name,
        "url": r.url,
        "verified": true,
    });
    if mine {
        v["connection_id"] = json!(r.id.to_string());
        v["visibility"] = json!(r.visibility);
        v["show_activity"] = json!(r.show_activity);
    }
    v
}

async fn mine(state: &AppState, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLS} FROM user_connections WHERE user_id = ? ORDER BY created_at"
    ))
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.iter().map(|r| row_json(r, true)).collect())
}

/// Connections anyone can see on a profile.
pub async fn public_for(state: &AppState, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLS} FROM user_connections WHERE user_id = ? AND visibility = 1 ORDER BY created_at"
    ))
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.iter().map(|r| row_json(r, false)).collect())
}

pub async fn list(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(mine(&state, user.id).await?))
}

/// Where to send the browser to link an account.
pub async fn authorize(
    State(state): State<AppState>,
    user: AuthUser,
    Path(kind): Path<String>,
) -> ApiResult<Json<Value>> {
    if !configured(&state, &kind) {
        return Err(ApiError::NotFound("Connection type"));
    }
    let st = make_state(&state, &kind, user.id);
    let redirect = redirect_uri(&state, &kind);
    let url = if kind == "steam" {
        let return_to = format!("{redirect}?state={}", enc(&st));
        format!(
            "{STEAM_OPENID}?openid.ns={}&openid.mode=checkid_setup&openid.return_to={}&openid.realm={}&openid.identity={}&openid.claimed_id={}",
            enc("http://specs.openid.net/auth/2.0"),
            enc(&return_to),
            enc(&public_url(&state)),
            enc("http://specs.openid.net/auth/2.0/identifier_select"),
            enc("http://specs.openid.net/auth/2.0/identifier_select"),
        )
    } else {
        let p = provider(&kind).ok_or(ApiError::NotFound("Connection type"))?;
        let c = &state.cfg.connections[&kind];
        let mut url = format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&state={}",
            p.authorize,
            enc(&c.client_id),
            enc(&redirect),
            enc(&st)
        );
        if !p.scope.is_empty() {
            url.push_str(&format!("&scope={}", enc(p.scope)));
        }
        if kind == "reddit" {
            url.push_str("&duration=temporary");
        }
        url
    };
    Ok(Json(json!({ "url": url })))
}

/// A small page the service sends the browser back to. It tells the app and closes itself.
fn finish_page(state: &AppState, kind: &str, ok: bool, message: &str) -> Response {
    let target = format!(
        "{}/app?connection={}&connection_status={}",
        public_url(state),
        enc(kind),
        if ok { "ok" } else { "error" }
    );
    let body = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Phoenix Connect</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>body{{font-family:system-ui,sans-serif;background:#1e1f22;color:#f2f3f5;display:grid;place-items:center;min-height:100vh;margin:0}}a{{color:#ff8a3d}}</style></head>
<body><main><h1>{title}</h1><p>{message}</p><p><a href="{target}">Back to Phoenix Connect</a></p></main>
<script>try{{if(window.opener){{window.opener.postMessage({{type:"phoenix-connection",kind:{kind_js},ok:{ok}}},location.origin);window.close();}}}}catch(e){{}}</script>
</body></html>"#,
        title = if ok { "Account connected" } else { "Couldn't connect" },
        message = html_escape(message),
        target = html_escape(&target),
        kind_js = serde_json::to_string(kind).unwrap_or_default(),
        ok = ok,
    );
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

struct Linked {
    account_id: String,
    name: String,
    url: Option<String>,
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

pub async fn callback(
    State(state): State<AppState>,
    Path(kind): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let name = provider(&kind)
        .map(|p| p.name)
        .unwrap_or(if kind == "steam" { "Steam" } else { "that service" });
    if !configured(&state, &kind) {
        return finish_page(&state, &kind, false, "This server doesn't support that service.");
    }
    let Some(user_id) = q.get("state").and_then(|s| check_state(&state, &kind, s)) else {
        return finish_page(
            &state,
            &kind,
            false,
            "This link expired. Start again from Settings > Connections.",
        );
    };
    let linked = if kind == "steam" {
        steam_verify(&state, &q).await
    } else if let Some(code) = q.get("code") {
        oauth_exchange(&state, &kind, code).await
    } else {
        Err(anyhow::anyhow!("no code"))
    };
    let linked = match linked {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("connection {kind} for {user_id} failed: {e:#}");
            return finish_page(
                &state,
                &kind,
                false,
                &format!("{name} didn't confirm the account. Try again."),
            );
        }
    };
    match save(&state, user_id, &kind, linked).await {
        Ok(()) => {
            if let Ok(list) = mine(&state, user_id).await {
                state.gateway.dispatch(
                    Target::Users(vec![user_id]),
                    "USER_CONNECTIONS_UPDATE",
                    json!({ "connections": list }),
                );
            }
            finish_page(
                &state,
                &kind,
                true,
                &format!("Your {name} account is now connected. You can close this window."),
            )
        }
        Err(e) => {
            tracing::error!("saving connection failed: {e}");
            finish_page(&state, &kind, false, "Something went wrong. Try again.")
        }
    }
}

async fn save(state: &AppState, user_id: u64, kind: &str, l: Linked) -> ApiResult<()> {
    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM user_connections WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    if count.0 >= 20 {
        return Err(ApiError::bad("You can connect up to 20 accounts."));
    }
    let expires = l
        .expires_in
        .map(|s| chrono::Utc::now() + chrono::Duration::seconds(s - 60));
    sqlx::query(
        "INSERT INTO user_connections (id, user_id, type, account_id, name, url, access_token, refresh_token, token_expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE name = VALUES(name), url = VALUES(url), access_token = VALUES(access_token), \
         refresh_token = COALESCE(VALUES(refresh_token), refresh_token), token_expires_at = VALUES(token_expires_at)",
    )
    .bind(state.id())
    .bind(user_id)
    .bind(kind)
    .bind(&l.account_id)
    .bind(l.name.chars().take(100).collect::<String>())
    .bind(&l.url)
    .bind(&l.access_token)
    .bind(&l.refresh_token)
    .bind(expires)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn token_request(
    state: &AppState,
    kind: &str,
    form: &[(&str, &str)],
) -> anyhow::Result<Value> {
    let p = provider(kind).ok_or_else(|| anyhow::anyhow!("unknown provider"))?;
    let c = &state.cfg.connections[kind];
    let mut req = client()
        .post(p.token)
        .header(header::ACCEPT, "application/json");
    let mut form: Vec<(&str, &str)> = form.to_vec();
    // Spotify and Reddit want the app's credentials as Basic auth; the others in the form.
    if kind == "spotify" || kind == "reddit" {
        req = req.basic_auth(&c.client_id, Some(&c.client_secret));
    } else {
        form.push(("client_id", &c.client_id));
        form.push(("client_secret", &c.client_secret));
    }
    let res = req.form(&form).send().await?;
    let status = res.status();
    let v: Value = res.json().await?;
    anyhow::ensure!(
        status.is_success() && v["access_token"].is_string(),
        "token exchange failed ({status}): {}",
        v.get("error").cloned().unwrap_or_default()
    );
    Ok(v)
}

async fn oauth_exchange(state: &AppState, kind: &str, code: &str) -> anyhow::Result<Linked> {
    let redirect = redirect_uri(state, kind);
    let tok = token_request(
        state,
        kind,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &redirect),
        ],
    )
    .await?;
    let access = tok["access_token"].as_str().unwrap_or_default().to_owned();
    let c = &state.cfg.connections[kind];
    let get = |url: &str| client().get(url).bearer_auth(&access);
    let (account_id, name, url) = match kind {
        "github" => {
            let u: Value = get("https://api.github.com/user").send().await?.json().await?;
            (
                u["id"].as_u64().map(|i| i.to_string()),
                u["login"].as_str().map(str::to_owned),
                u["html_url"].as_str().map(str::to_owned),
            )
        }
        "twitch" => {
            let u: Value = get("https://api.twitch.tv/helix/users")
                .header("Client-Id", &c.client_id)
                .send()
                .await?
                .json()
                .await?;
            let d = &u["data"][0];
            let login = d["login"].as_str().unwrap_or_default();
            (
                d["id"].as_str().map(str::to_owned),
                d["display_name"].as_str().or(Some(login)).map(str::to_owned),
                Some(format!("https://twitch.tv/{login}")),
            )
        }
        "spotify" => {
            let u: Value = get("https://api.spotify.com/v1/me").send().await?.json().await?;
            (
                u["id"].as_str().map(str::to_owned),
                u["display_name"].as_str().or(u["id"].as_str()).map(str::to_owned),
                u["external_urls"]["spotify"].as_str().map(str::to_owned),
            )
        }
        "reddit" => {
            let u: Value = get("https://oauth.reddit.com/api/v1/me").send().await?.json().await?;
            let n = u["name"].as_str().unwrap_or_default();
            (
                u["id"].as_str().map(str::to_owned),
                Some(n.to_owned()),
                Some(format!("https://www.reddit.com/user/{n}")),
            )
        }
        "youtube" => {
            let u: Value = get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
                .send()
                .await?
                .json()
                .await?;
            let ch = &u["items"][0];
            let id = ch["id"].as_str().map(str::to_owned);
            let url = id.as_ref().map(|i| format!("https://www.youtube.com/channel/{i}"));
            (id, ch["snippet"]["title"].as_str().map(str::to_owned), url)
        }
        _ => anyhow::bail!("unknown provider"),
    };
    let (Some(account_id), Some(name)) = (account_id, name) else {
        anyhow::bail!("{kind} didn't return an account");
    };
    let keep = provider(kind).is_some_and(|p| p.keep_tokens);
    Ok(Linked {
        account_id,
        name,
        url,
        access_token: keep.then_some(access),
        refresh_token: keep
            .then(|| tok["refresh_token"].as_str().map(str::to_owned))
            .flatten(),
        expires_in: keep.then(|| tok["expires_in"].as_i64()).flatten(),
    })
}

/// Check a Steam OpenID login with Steam itself, then read the SteamID64 from it.
async fn steam_verify(state: &AppState, q: &HashMap<String, String>) -> anyhow::Result<Linked> {
    let claimed = q
        .get("openid.claimed_id")
        .ok_or_else(|| anyhow::anyhow!("no claimed id"))?;
    let steam_id = steam_id_from(claimed).ok_or_else(|| anyhow::anyhow!("bad claimed id"))?;
    let return_to = q.get("openid.return_to").map(String::as_str).unwrap_or("");
    anyhow::ensure!(
        return_to.starts_with(&redirect_uri(state, "steam")),
        "return_to doesn't match"
    );
    let mut form: Vec<(String, String)> = q
        .iter()
        .filter(|(k, _)| k.starts_with("openid."))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    form.retain(|(k, _)| k != "openid.mode");
    form.push(("openid.mode".into(), "check_authentication".into()));
    let text = client()
        .post(STEAM_OPENID)
        .form(&form)
        .send()
        .await?
        .text()
        .await?;
    anyhow::ensure!(text.contains("is_valid:true"), "Steam said the login isn't valid");
    let mut name = steam_id.clone();
    let key = &state.cfg.connections["steam"].api_key;
    if !key.is_empty() {
        let url = format!(
            "https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/?key={}&steamids={steam_id}",
            enc(key)
        );
        if let Ok(res) = client().get(url).send().await {
            if let Ok(v) = res.json::<Value>().await {
                if let Some(n) = v["response"]["players"][0]["personaname"].as_str() {
                    name = n.to_owned();
                }
            }
        }
    }
    Ok(Linked {
        url: Some(format!("https://steamcommunity.com/profiles/{steam_id}")),
        account_id: steam_id,
        name,
        access_token: None,
        refresh_token: None,
        expires_in: None,
    })
}

fn steam_id_from(claimed: &str) -> Option<String> {
    let id = claimed
        .strip_prefix("https://steamcommunity.com/openid/id/")
        .or_else(|| claimed.strip_prefix("http://steamcommunity.com/openid/id/"))?;
    (id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

#[derive(Deserialize)]
pub struct UpdateBody {
    visibility: Option<u8>,
    show_activity: Option<bool>,
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(cid): Path<String>,
    Json(b): Json<UpdateBody>,
) -> ApiResult<Json<Vec<Value>>> {
    let cid = crate::routes::id(&cid)?;
    let res = sqlx::query(
        "UPDATE user_connections SET visibility = COALESCE(?, visibility), show_activity = COALESCE(?, show_activity) \
         WHERE id = ? AND user_id = ?",
    )
    .bind(b.visibility.map(|v| v.min(1)))
    .bind(b.show_activity)
    .bind(cid)
    .bind(user.id)
    .execute(&state.db)
    .await?;
    if res.rows_affected() == 0 {
        let exists: Option<(u64,)> =
            sqlx::query_as("SELECT id FROM user_connections WHERE id = ? AND user_id = ?")
                .bind(cid)
                .bind(user.id)
                .fetch_optional(&state.db)
                .await?;
        if exists.is_none() {
            return Err(ApiError::NotFound("Connection"));
        }
    }
    if b.show_activity == Some(false) && state.gateway.set_server_activity(user.id, "spotify", None) {
        let status = state.gateway.status_of(user.id);
        crate::gateway::broadcast_presence(&state, user.id, &status).await;
    }
    let list = mine(&state, user.id).await?;
    state.gateway.dispatch(
        Target::Users(vec![user.id]),
        "USER_CONNECTIONS_UPDATE",
        json!({ "connections": list }),
    );
    Ok(Json(list))
}

pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(cid): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let cid = crate::routes::id(&cid)?;
    let row: Option<(String,)> =
        sqlx::query_as("SELECT type FROM user_connections WHERE id = ? AND user_id = ?")
            .bind(cid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((kind,)) = row else {
        return Err(ApiError::NotFound("Connection"));
    };
    sqlx::query("DELETE FROM user_connections WHERE id = ? AND user_id = ?")
        .bind(cid)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    if kind == "spotify" && state.gateway.set_server_activity(user.id, "spotify", None) {
        let status = state.gateway.status_of(user.id);
        crate::gateway::broadcast_presence(&state, user.id, &status).await;
    }
    let list = mine(&state, user.id).await?;
    state.gateway.dispatch(
        Target::Users(vec![user.id]),
        "USER_CONNECTIONS_UPDATE",
        json!({ "connections": list }),
    );
    Ok(Json(list))
}

// ---- Spotify listening activity ----

#[derive(sqlx::FromRow)]
struct SpotifyRow {
    id: u64,
    user_id: u64,
    access_token: Option<String>,
    refresh_token: Option<String>,
    token_expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// While someone with Spotify connected is online, show what they're listening to.
/// Runs on the cluster leader.
pub async fn spotify_loop(state: AppState) {
    if !configured(&state, "spotify") {
        return;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(20));
    loop {
        tick.tick().await;
        if !state.gateway.is_leader() {
            continue;
        }
        if let Err(e) = spotify_sweep(&state).await {
            tracing::warn!("spotify activity: {e}");
        }
    }
}

async fn spotify_sweep(state: &AppState) -> ApiResult<()> {
    let rows: Vec<SpotifyRow> = sqlx::query_as(
        "SELECT id, user_id, access_token, refresh_token, token_expires_at FROM user_connections \
         WHERE type = 'spotify' AND show_activity AND refresh_token IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await?;
    let mut seen = std::collections::HashSet::new();
    for r in rows {
        if state.gateway.status_of(r.user_id) == "offline" || !seen.insert(r.user_id) {
            continue;
        }
        let activity = match now_playing(state, &r).await {
            Ok(a) => a,
            Err(e) => {
                tracing::debug!("spotify for {}: {e:#}", r.user_id);
                None
            }
        };
        if state
            .gateway
            .set_server_activity(r.user_id, "spotify", activity)
        {
            let status = state.gateway.status_of(r.user_id);
            crate::gateway::broadcast_presence(state, r.user_id, &status).await;
        }
    }
    // People who went offline or turned it off.
    for uid in state.gateway.server_activity_users("spotify") {
        if !seen.contains(&uid) {
            state.gateway.set_server_activity(uid, "spotify", None);
        }
    }
    Ok(())
}

async fn now_playing(state: &AppState, r: &SpotifyRow) -> anyhow::Result<Option<Value>> {
    let expired = r
        .token_expires_at
        .is_none_or(|t| t <= chrono::Utc::now());
    let token = if expired || r.access_token.is_none() {
        let refresh = r.refresh_token.clone().unwrap_or_default();
        let tok = token_request(
            state,
            "spotify",
            &[("grant_type", "refresh_token"), ("refresh_token", &refresh)],
        )
        .await?;
        let access = tok["access_token"].as_str().unwrap_or_default().to_owned();
        let exp = chrono::Utc::now()
            + chrono::Duration::seconds(tok["expires_in"].as_i64().unwrap_or(3600) - 60);
        sqlx::query(
            "UPDATE user_connections SET access_token = ?, token_expires_at = ?, \
             refresh_token = COALESCE(?, refresh_token) WHERE id = ?",
        )
        .bind(&access)
        .bind(exp)
        .bind(tok["refresh_token"].as_str())
        .bind(r.id)
        .execute(&state.db)
        .await?;
        access
    } else {
        r.access_token.clone().unwrap_or_default()
    };
    let res = client()
        .get("https://api.spotify.com/v1/me/player/currently-playing")
        .bearer_auth(token)
        .send()
        .await?;
    if res.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    anyhow::ensure!(res.status().is_success(), "status {}", res.status());
    let v: Value = res.json().await?;
    Ok(spotify_activity(&v, chrono::Utc::now().timestamp_millis()))
}

/// Turn Spotify's "currently playing" into a Listening activity.
fn spotify_activity(v: &Value, now_ms: i64) -> Option<Value> {
    if !v["is_playing"].as_bool().unwrap_or(false) || v["currently_playing_type"] != "track" {
        return None;
    }
    let item = &v["item"];
    let title = item["name"].as_str()?;
    let artists: Vec<&str> = item["artists"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect())
        .unwrap_or_default();
    let progress = v["progress_ms"].as_i64().unwrap_or(0);
    let duration = item["duration_ms"].as_i64().unwrap_or(0);
    let start = now_ms - progress;
    let mut a = json!({
        "type": 2,
        "name": "Spotify",
        "details": title,
        "state": artists.join(", "),
        "timestamps": { "start": start, "end": start + duration },
        "assets": { "large_text": item["album"]["name"] },
        "sync_id": item["id"],
        "url": item["external_urls"]["spotify"],
    });
    if let Some(img) = item["album"]["images"][0]["url"].as_str() {
        a["assets"]["large_image"] = json!(img);
    }
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_ids() {
        assert_eq!(
            steam_id_from("https://steamcommunity.com/openid/id/76561197960287930").as_deref(),
            Some("76561197960287930")
        );
        assert!(steam_id_from("https://evil.test/openid/id/76561197960287930").is_none());
        assert!(steam_id_from("https://steamcommunity.com/openid/id/123").is_none());
    }

    #[test]
    fn spotify_listening() {
        let v = json!({
            "is_playing": true, "currently_playing_type": "track", "progress_ms": 1000,
            "item": { "id": "t1", "name": "Song", "duration_ms": 5000,
                "artists": [{ "name": "A" }, { "name": "B" }],
                "album": { "name": "Album", "images": [{ "url": "https://i.scdn.co/image/x" }] },
                "external_urls": { "spotify": "https://open.spotify.com/track/t1" } }
        });
        let a = spotify_activity(&v, 10_000).unwrap();
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "Song");
        assert_eq!(a["state"], "A, B");
        assert_eq!(a["timestamps"]["start"], 9_000);
        assert_eq!(a["timestamps"]["end"], 14_000);
        assert_eq!(a["assets"]["large_image"], "https://i.scdn.co/image/x");
        let mut paused = v.clone();
        paused["is_playing"] = json!(false);
        assert!(spotify_activity(&paused, 0).is_none());
    }

    #[test]
    fn url_encoding() {
        assert_eq!(enc("a b/c"), "a%20b%2Fc");
    }
}
