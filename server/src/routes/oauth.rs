//! OAuth2 for apps: "Sign in with Phoenix" (the authorization code grant, with PKCE), adding apps
//! to your own account, and the token endpoints. Shapes and URLs follow Discord's, so Discord
//! OAuth2 client libraries work by changing the base URL.
//!
//! Access tokens (`phxo_…`) only work on a few read-only endpoints, depending on their scopes:
//! `identify` → GET /users/@me (`email` adds the address), `guilds` → GET /users/@me/guilds,
//! and GET /oauth2/@me. They never work as a login session.

use super::apps::{load_app, AppRow};
use super::id;
use crate::auth::{token_hash, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::models;
use crate::perms;
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap};
use axum::Json;
use base64::Engine;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const CODE_MINUTES: i64 = 10;
const ACCESS_SECONDS: i64 = 7 * 24 * 3600;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

fn random(prefix: &str) -> String {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("{prefix}{}", B64.encode(b))
}

/// A redirect URL must be one the developer saved, exactly.
pub fn check_redirect(app: &AppRow, uri: &str) -> ApiResult<()> {
    let saved: Vec<String> = app.redirect_uris.as_deref().and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
    if saved.iter().any(|u| u == uri) {
        Ok(())
    } else {
        Err(ApiError::bad("That redirect link isn't one of this app's redirect links. Add it in the developer portal."))
    }
}

/// Make a one-time code for the app and say where to send the person.
pub async fn issue_code(
    state: &AppState,
    app: &AppRow,
    user_id: u64,
    redirect_uri: &str,
    scopes: &[&str],
    oauth_state: Option<&str>,
    code_challenge: Option<&str>,
) -> ApiResult<String> {
    check_redirect(app, redirect_uri)?;
    if let Some(c) = code_challenge {
        if !(43..=128).contains(&c.len()) || !c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err(ApiError::bad("Bad code_challenge (use S256)."));
        }
    }
    let code = random("");
    sqlx::query(&format!(
        "INSERT INTO oauth_codes (code_hash, application_id, user_id, redirect_uri, scopes, code_challenge, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP(3) + INTERVAL {CODE_MINUTES} MINUTE)"
    ))
    .bind(token_hash(&code))
    .bind(app.id)
    .bind(user_id)
    .bind(redirect_uri)
    .bind(scopes.join(" "))
    .bind(code_challenge)
    .execute(&state.db)
    .await?;
    let mut url = reqwest::Url::parse(redirect_uri).map_err(|_| ApiError::bad("Bad redirect link."))?;
    url.query_pairs_mut().append_pair("code", &code);
    if let Some(s) = oauth_state {
        url.query_pairs_mut().append_pair("state", s);
    }
    Ok(url.to_string())
}

/// POST /applications/{id}/secret/reset: a new client secret, shown once.
pub async fn reset_secret(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let app = load_app(&state, id(&app_id)?).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.owner_id != user.id {
        return Err(ApiError::NotFound("Application"));
    }
    let secret = random("");
    sqlx::query("UPDATE applications SET client_secret_hash = ? WHERE id = ?")
        .bind(token_hash(&secret))
        .bind(app.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "secret": secret })))
}

#[derive(Deserialize, Default)]
pub struct TokenBody {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    refresh_token: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    code_verifier: Option<String>,
    /// For revoke.
    token: Option<String>,
}

/// Form (Discord's way) or JSON, plus HTTP Basic client credentials.
fn read_body(headers: &HeaderMap, body: &Bytes) -> ApiResult<TokenBody> {
    let json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|c| c.starts_with("application/json"));
    let mut b: TokenBody = if json {
        serde_json::from_slice(body).map_err(|e| ApiError::bad(e.to_string()))?
    } else {
        serde_urlencoded::from_bytes(body).map_err(|e| ApiError::bad(e.to_string()))?
    };
    if let Some(basic) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Basic ")) {
        let decoded = base64::engine::general_purpose::STANDARD.decode(basic.trim()).map_err(|_| ApiError::Unauthorized)?;
        let decoded = String::from_utf8(decoded).map_err(|_| ApiError::Unauthorized)?;
        let (cid, secret) = decoded.split_once(':').ok_or(ApiError::Unauthorized)?;
        b.client_id = Some(cid.to_owned());
        b.client_secret = Some(secret.to_owned());
    }
    Ok(b)
}

fn oauth_error(code: &str, description: &str) -> ApiError {
    ApiError::bad(format!("{code}: {description}"))
}

/// The app, checking its secret when one is given (or required).
async fn client(state: &AppState, b: &TokenBody, secret_required: bool) -> ApiResult<AppRow> {
    let cid = b.client_id.as_deref().ok_or_else(|| oauth_error("invalid_client", "client_id is missing"))?;
    let app = load_app(state, id(cid)?).await?.ok_or_else(|| oauth_error("invalid_client", "unknown client"))?;
    match b.client_secret.as_deref() {
        Some(secret) => {
            let row: Option<(Option<Vec<u8>>,)> = sqlx::query_as("SELECT client_secret_hash FROM applications WHERE id = ?")
                .bind(app.id)
                .fetch_optional(&state.db)
                .await?;
            let ok = row.and_then(|r| r.0).is_some_and(|h| h == token_hash(secret));
            if !ok {
                return Err(oauth_error("invalid_client", "wrong client secret"));
            }
        }
        None if secret_required => return Err(oauth_error("invalid_client", "client_secret is missing")),
        None => {}
    }
    Ok(app)
}

async fn grant(state: &AppState, app_id: u64, user_id: u64, scopes: &str) -> ApiResult<Value> {
    let access = random("phxo_");
    let refresh = random("phxr_");
    sqlx::query(&format!(
        "INSERT INTO oauth_tokens (id, access_hash, refresh_hash, application_id, user_id, scopes, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP(3) + INTERVAL {ACCESS_SECONDS} SECOND)"
    ))
    .bind(state.id())
    .bind(token_hash(&access))
    .bind(token_hash(&refresh))
    .bind(app_id)
    .bind(user_id)
    .bind(scopes)
    .execute(&state.db)
    .await?;
    Ok(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": ACCESS_SECONDS,
        "refresh_token": refresh,
        "scope": scopes,
    }))
}

/// POST /oauth2/token: trade a code (or a refresh token) for an access token.
pub async fn token(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let b = read_body(&headers, &body)?;
    match b.grant_type.as_deref() {
        Some("authorization_code") => {
            let code = b.code.as_deref().ok_or_else(|| oauth_error("invalid_request", "code is missing"))?;
            type Row = (u64, u64, String, String, Option<String>);
            let row: Option<Row> = sqlx::query_as(
                "SELECT application_id, user_id, redirect_uri, scopes, code_challenge FROM oauth_codes WHERE code_hash = ? AND expires_at > CURRENT_TIMESTAMP(3)",
            )
            .bind(token_hash(code))
            .fetch_optional(&state.db)
            .await?;
            // Codes work once, whatever happens next.
            sqlx::query("DELETE FROM oauth_codes WHERE code_hash = ? OR expires_at < CURRENT_TIMESTAMP(3)")
                .bind(token_hash(code))
                .execute(&state.db)
                .await?;
            let (app_id, user_id, redirect, scopes, challenge) = row.ok_or_else(|| oauth_error("invalid_grant", "the code is wrong, used, or expired"))?;
            let app = client(&state, &b, challenge.is_none()).await?;
            if app.id != app_id {
                return Err(oauth_error("invalid_grant", "the code is for another app"));
            }
            if b.redirect_uri.as_deref() != Some(redirect.as_str()) {
                return Err(oauth_error("invalid_grant", "redirect_uri doesn't match"));
            }
            if let Some(ch) = challenge {
                let verifier = b.code_verifier.as_deref().ok_or_else(|| oauth_error("invalid_grant", "code_verifier is missing"))?;
                if B64.encode(Sha256::digest(verifier.as_bytes())) != ch {
                    return Err(oauth_error("invalid_grant", "code_verifier doesn't match"));
                }
            }
            Ok(Json(grant(&state, app_id, user_id, &scopes).await?))
        }
        Some("refresh_token") => {
            let refresh = b.refresh_token.as_deref().ok_or_else(|| oauth_error("invalid_request", "refresh_token is missing"))?;
            let app = client(&state, &b, false).await?;
            let row: Option<(u64, u64, String)> = sqlx::query_as("SELECT id, user_id, scopes FROM oauth_tokens WHERE refresh_hash = ? AND application_id = ?")
                .bind(token_hash(refresh))
                .bind(app.id)
                .fetch_optional(&state.db)
                .await?;
            let (tid, user_id, scopes) = row.ok_or_else(|| oauth_error("invalid_grant", "unknown refresh token"))?;
            sqlx::query("DELETE FROM oauth_tokens WHERE id = ?").bind(tid).execute(&state.db).await?;
            Ok(Json(grant(&state, app.id, user_id, &scopes).await?))
        }
        _ => Err(oauth_error("unsupported_grant_type", "use authorization_code or refresh_token")),
    }
}

/// POST /oauth2/token/revoke: sign the app out (access or refresh token).
pub async fn revoke(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let b = read_body(&headers, &body)?;
    let app = client(&state, &b, false).await?;
    let t = b.token.as_deref().unwrap_or("");
    sqlx::query("DELETE FROM oauth_tokens WHERE application_id = ? AND (access_hash = ? OR refresh_hash = ?)")
        .bind(app.id)
        .bind(token_hash(t))
        .bind(token_hash(t))
        .execute(&state.db)
        .await?;
    Ok(Json(json!({})))
}

/// Someone signed in to an app with OAuth2.
pub struct OAuthUser {
    pub user_id: u64,
    pub application_id: u64,
    pub scopes: Vec<String>,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

impl OAuthUser {
    pub fn has(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

/// A person, either signed in to Phoenix or through an app's OAuth2 token.
pub enum Caller {
    Session(AuthUser),
    OAuth(OAuthUser),
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let raw = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).ok_or(ApiError::Unauthorized)?;
        let tok = raw.strip_prefix("Bearer ").unwrap_or(raw).trim();
        if !tok.starts_with("phxo_") {
            return Ok(Caller::Session(AuthUser::from_request_parts(parts, state).await?));
        }
        let row: Option<(u64, u64, String, chrono::DateTime<chrono::Utc>, bool, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
            "SELECT t.user_id, t.application_id, t.scopes, t.expires_at, u.banned, u.suspended_until FROM oauth_tokens t JOIN users u ON u.id = t.user_id \
             WHERE t.access_hash = ? AND t.expires_at > CURRENT_TIMESTAMP(3)",
        )
        .bind(token_hash(tok))
        .fetch_optional(&state.db)
        .await?;
        let (user_id, application_id, scopes, expires_at, banned, suspended) = row.ok_or(ApiError::Unauthorized)?;
        if banned || suspended.is_some_and(|s| s > chrono::Utc::now()) {
            return Err(ApiError::Unauthorized);
        }
        Ok(Caller::OAuth(OAuthUser { user_id, application_id, scopes: scopes.split(' ').map(str::to_owned).collect(), expires_at }))
    }
}

fn need(o: &OAuthUser, scope: &str) -> ApiResult<()> {
    if o.has(scope) {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!("This token needs the \"{scope}\" scope.")))
    }
}

/// What an app sees of the person with `identify` (and `email`).
pub async fn oauth_user_json(state: &AppState, o: &OAuthUser) -> ApiResult<Value> {
    let u = models::load_user(&state.db, o.user_id).await?.ok_or(ApiError::NotFound("User"))?;
    let mut v = serde_json::to_value(&u).unwrap_or_default();
    v["global_name"] = json!(u.display_name);
    if o.has("email") {
        let (email,): (String,) = sqlx::query_as("SELECT email FROM users WHERE id = ?")
            .bind(o.user_id)
            .fetch_one(&state.db)
            .await?;
        v["email"] = json!(email);
        // Phoenix doesn't check email addresses yet.
        v["verified"] = json!(false);
    }
    Ok(v)
}

/// GET /oauth2/@me: the app, the scopes, and (with `identify`) the person.
pub async fn me(State(state): State<AppState>, caller: Caller) -> ApiResult<Json<Value>> {
    let Caller::OAuth(o) = caller else {
        return Err(ApiError::bad("Use an OAuth2 access token."));
    };
    let app = load_app(&state, o.application_id).await?.ok_or(ApiError::NotFound("Application"))?;
    let mut v = json!({ "application": app.public_json(), "scopes": o.scopes, "expires": o.expires_at });
    if o.has("identify") {
        v["user"] = oauth_user_json(&state, &o).await?;
    }
    Ok(Json(v))
}

/// GET /users/@me/guilds: servers you're in, in Discord's short shape (`guilds` scope for apps).
pub async fn my_guilds(State(state): State<AppState>, caller: Caller) -> ApiResult<Json<Vec<Value>>> {
    let user_id = match &caller {
        Caller::Session(u) => u.id,
        Caller::OAuth(o) => {
            need(o, "guilds")?;
            o.user_id
        }
    };
    let rows: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at LIMIT 200")
        .bind(user_id)
        .fetch_all(&state.db)
        .await?;
    let mut out = Vec::new();
    for (sid,) in rows {
        let Some(s) = models::load_server(&state.db, sid).await? else { continue };
        let p = perms::server_perms(&state.db, sid, user_id).await?.unwrap_or(0);
        out.push(json!({
            "id": sid.to_string(),
            "name": s.name,
            "icon": s.icon_url,
            "owner": s.owner_id == user_id,
            "permissions": p.to_string(),
            "features": [],
        }));
    }
    Ok(Json(out))
}

/// The OAuth2 side of GET /users/@me (`identify`).
pub fn require_identify(o: &OAuthUser) -> ApiResult<()> {
    need(o, "identify")
}

/// GET /users/@me/applications: apps you've added to your account or signed in to.
pub async fn my_apps(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Value>>> {
    user.require_human()?;
    let rows: Vec<(u64, String)> = sqlx::query_as(
        "SELECT application_id, scopes FROM user_app_installs WHERE user_id = ? \
         UNION SELECT application_id, GROUP_CONCAT(DISTINCT scopes SEPARATOR ' ') FROM oauth_tokens WHERE user_id = ? AND expires_at > CURRENT_TIMESTAMP(3) GROUP BY application_id",
    )
    .bind(user.id)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut by_app: std::collections::BTreeMap<u64, std::collections::BTreeSet<String>> = Default::default();
    for (a, scopes) in rows {
        by_app.entry(a).or_default().extend(scopes.split(' ').filter(|s| !s.is_empty()).map(str::to_owned));
    }
    let mut out = Vec::new();
    for (a, scopes) in by_app {
        let Some(app) = load_app(&state, a).await? else { continue };
        let installed: Option<(u64,)> = sqlx::query_as("SELECT application_id FROM user_app_installs WHERE application_id = ? AND user_id = ?")
            .bind(a)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
        let mut v = app.public_json();
        v["bot"] = serde_json::to_value(models::load_user(&state.db, a).await?).unwrap_or_default();
        out.push(json!({ "application": v, "scopes": scopes, "installed": installed.is_some() }));
    }
    Ok(Json(out))
}

/// DELETE /users/@me/applications/{id}: remove the app from your account and sign it out.
pub async fn remove_my_app(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    user.require_human()?;
    let aid = id(&app_id)?;
    sqlx::query("DELETE FROM user_app_installs WHERE application_id = ? AND user_id = ?").bind(aid).bind(user.id).execute(&state.db).await?;
    sqlx::query("DELETE FROM oauth_tokens WHERE application_id = ? AND user_id = ?").bind(aid).bind(user.id).execute(&state.db).await?;
    state.gateway.dispatch(
        crate::gateway::Target::Users(vec![user.id]),
        "APPLICATION_COMMAND_PERMISSIONS_UPDATE",
        json!({ "application_id": aid.to_string() }),
    );
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256() {
        // RFC 7636 appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(B64.encode(Sha256::digest(verifier.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
