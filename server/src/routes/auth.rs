use crate::auth::{hash_password, new_session_token, verify_password, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::models;
use crate::state::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use totp_rs::{Algorithm, Secret, TOTP};

/// The first 200 accounts get the Early Phoenix badge.
pub const EARLY_PHOENIX_LIMIT: i64 = 200;

#[derive(Deserialize)]
pub struct RegisterBody {
    username: String,
    email: String,
    password: String,
    display_name: Option<String>,
}

pub fn valid_username(u: &str) -> bool {
    (2..=32).contains(&u.len())
        && u.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        && !u.contains("..")
}

fn user_agent(headers: &HeaderMap) -> Option<String> {
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(255).collect())
}

pub async fn start_session(state: &AppState, user_id: u64, headers: &HeaderMap) -> ApiResult<String> {
    let (token, hash) = new_session_token();
    sqlx::query("INSERT INTO sessions (token_hash, user_id, user_agent) VALUES (?, ?, ?)")
        .bind(hash)
        .bind(user_id)
        .bind(user_agent(headers))
        .execute(&state.db)
        .await?;
    Ok(token)
}

pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> ApiResult<Json<Value>> {
    let username = body.username.trim().to_lowercase();
    let email = body.email.trim().to_lowercase();
    if !valid_username(&username) {
        return Err(ApiError::bad(
            "Usernames are 2 to 32 characters: lowercase letters, numbers, _ and . only.",
        ));
    }
    if crate::official::reserved_username(&username) {
        return Err(ApiError::Conflict(
            "That username is reserved. Try another one.".into(),
        ));
    }
    if !email.contains('@') || email.len() > 255 {
        return Err(ApiError::bad("Enter a valid email address."));
    }
    if body.password.len() < 8 {
        return Err(ApiError::bad("Passwords need at least 8 characters."));
    }
    let hash = hash_password(&body.password)?;
    let id = state.id();

    let mut tx = state.db.begin().await?;
    // Lock the users table range so the "first account" and "first 200" checks can't race.
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users FOR UPDATE")
        .fetch_one(&mut *tx)
        .await?;
    if count > 0 && !state.cfg.registration_open() {
        return Err(ApiError::forbidden("Sign-up is closed on this server."));
    }
    let taken: Option<(u64,)> =
        sqlx::query_as("SELECT id FROM users WHERE username = ? OR email = ?")
            .bind(&username)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    if taken.is_some() {
        return Err(ApiError::Conflict(
            "That username or email is already in use.".into(),
        ));
    }
    let is_owner = count == 0;
    sqlx::query(
        "INSERT INTO users (id, username, display_name, email, password_hash, staff_rank) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(&username)
    .bind(body.display_name.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(&email)
    .bind(&hash)
    .bind(is_owner.then_some("owner"))
    .execute(&mut *tx)
    .await?;
    if is_owner {
        sqlx::query("INSERT INTO badges (user_id, badge) VALUES (?, 'founder')")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO staff_audit_log (id, actor_id, action, target_user_id, details) VALUES (?, NULL, 'owner_created', ?, 'First account on this instance')")
            .bind(state.id())
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if count < EARLY_PHOENIX_LIMIT {
        sqlx::query("INSERT INTO badges (user_id, badge) VALUES (?, 'early_phoenix')")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    let token = start_session(&state, id, &headers).await?;
    let me = models::load_me(&state.db, id).await?;
    Ok(Json(json!({ "token": token, "user": me })))
}

#[derive(Deserialize)]
pub struct LoginBody {
    /// Username or email.
    login: String,
    password: String,
    /// 6-digit code when two-factor is on.
    code: Option<String>,
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> ApiResult<Json<Value>> {
    let login = body.login.trim().to_lowercase();
    #[allow(clippy::type_complexity)]
    let row: Option<(u64, String, String, bool, Option<String>, bool, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT id, username, password_hash, totp_enabled, totp_secret, banned, suspended_until FROM users WHERE username = ? OR email = ?",
    )
    .bind(&login)
    .bind(&login)
    .fetch_optional(&state.db)
    .await?;
    let bad = || ApiError::BadRequest("Wrong username, email or password.".into());
    let Some((id, username, hash, mfa, secret, banned, suspended_until)) = row else {
        // Spend the same time as a real check so timing doesn't reveal which accounts exist.
        let _ = verify_password(
            &body.password,
            "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$ZmFrZWhhc2hmYWtlaGFzaA",
        );
        return Err(bad());
    };
    if !verify_password(&body.password, &hash) {
        return Err(bad());
    }
    crate::auth::check_standing(banned, suspended_until)?;
    if mfa {
        let Some(code) = body.code.as_deref() else {
            return Ok(Json(json!({ "mfa_required": true })));
        };
        let secret = secret.ok_or_else(bad)?;
        if !check_totp(&secret, &username, code)? {
            return Err(ApiError::bad("That two-factor code is wrong or expired."));
        }
    }
    let token = start_session(&state, id, &headers).await?;
    let me = models::load_me(&state.db, id).await?;
    Ok(Json(json!({ "token": token, "user": me })))
}

pub async fn logout(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(&user.token_hash)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

fn totp(secret_b32: &str, username: &str) -> anyhow::Result<TOTP> {
    let bytes = Secret::Encoded(secret_b32.to_owned())
        .to_bytes()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        bytes,
        Some("Phoenix Connect".into()),
        username.to_owned(),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

fn check_totp(secret: &str, username: &str, code: &str) -> ApiResult<bool> {
    let t = totp(secret, username)?;
    Ok(t.check_current(code.trim()).unwrap_or(false))
}

pub async fn mfa_setup(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let (enabled,): (bool,) = sqlx::query_as("SELECT totp_enabled FROM users WHERE id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if enabled {
        return Err(ApiError::bad("Two-factor is already on."));
    }
    let secret = Secret::generate_secret().to_encoded().to_string();
    let t = totp(&secret, &user.username)?;
    sqlx::query("UPDATE users SET totp_secret = ? WHERE id = ?")
        .bind(&secret)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(
        json!({ "secret": secret, "otpauth_url": t.get_url() }),
    ))
}

#[derive(Deserialize)]
pub struct CodeBody {
    code: String,
}

pub async fn mfa_enable(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CodeBody>,
) -> ApiResult<Json<Value>> {
    let (secret,): (Option<String>,) = sqlx::query_as("SELECT totp_secret FROM users WHERE id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    let secret = secret.ok_or_else(|| ApiError::bad("Start two-factor setup first."))?;
    if !check_totp(&secret, &user.username, &body.code)? {
        return Err(ApiError::bad("That code is wrong or expired."));
    }
    sqlx::query("UPDATE users SET totp_enabled = TRUE WHERE id = ?")
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "mfa_enabled": true })))
}

pub async fn mfa_disable(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CodeBody>,
) -> ApiResult<Json<Value>> {
    let (secret, enabled): (Option<String>, bool) =
        sqlx::query_as("SELECT totp_secret, totp_enabled FROM users WHERE id = ?")
            .bind(user.id)
            .fetch_one(&state.db)
            .await?;
    if !enabled {
        return Err(ApiError::bad("Two-factor is not on."));
    }
    if !check_totp(
        secret.as_deref().unwrap_or_default(),
        &user.username,
        &body.code,
    )? {
        return Err(ApiError::bad("That code is wrong or expired."));
    }
    sqlx::query("UPDATE users SET totp_enabled = FALSE, totp_secret = NULL WHERE id = ?")
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "mfa_enabled": false })))
}

#[cfg(test)]
mod tests {
    use super::valid_username;

    #[test]
    fn usernames() {
        assert!(valid_username("phoenix_fan.1"));
        assert!(!valid_username("A"));
        assert!(!valid_username("Upper"));
        assert!(!valid_username("bad..dots"));
        assert!(!valid_username("has space"));
    }
}
