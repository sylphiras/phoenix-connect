use crate::error::ApiError;
use crate::state::AppState;
use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use rand::RngCore;
use sha2::{Digest, Sha256};

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("hash failed: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}

/// Returns (token for the client, sha256 hash stored in the database).
pub fn new_session_token() -> (String, Vec<u8>) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let token = format!("phx_{}", hex::encode(bytes));
    let hash = token_hash(&token);
    (token, hash)
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Banned and suspended accounts can't log in or use a session.
pub fn check_standing(
    banned: bool,
    suspended_until: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<(), ApiError> {
    if banned {
        return Err(ApiError::forbidden("This account is banned."));
    }
    if let Some(until) = suspended_until.filter(|u| *u > chrono::Utc::now()) {
        return Err(ApiError::forbidden(format!(
            "This account is suspended until {}.",
            until.format("%Y-%m-%d %H:%M UTC")
        )));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: u64,
    pub username: String,
    pub staff_rank: Option<String>,
    pub token_hash: Vec<u8>,
    /// A bot signed in with its bot token.
    pub bot: bool,
}

impl AuthUser {
    /// For things only people can do (friends, creating servers, account settings).
    pub fn require_human(&self) -> Result<(), ApiError> {
        if self.bot {
            return Err(ApiError::forbidden("Bots can't do this."));
        }
        Ok(())
    }
}

/// A bot token is `<base64 of the app id>.<random>`. Returns (token, hash to store).
pub fn new_bot_token(app_id: u64) -> (String, Vec<u8>) {
    use base64::Engine;
    let mut bytes = [0u8; 30];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let token = format!(
        "{}.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(app_id.to_string()),
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    );
    let hash = token_hash(&token);
    (token, hash)
}

/// Looks up a bot by its token (without the "Bot " prefix).
pub async fn bot_for_token(state: &AppState, token: &str) -> Result<AuthUser, ApiError> {
    let hash = token_hash(token);
    let row: Option<(u64, String, bool, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT u.id, u.username, u.banned, u.suspended_until FROM applications a JOIN users u ON u.id = a.id WHERE a.bot_token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let Some((id, username, banned, suspended_until)) = row else {
        return Err(ApiError::Unauthorized);
    };
    check_standing(banned, suspended_until)?;
    Ok(AuthUser {
        id,
        username,
        staff_rank: None,
        token_hash: hash,
        bot: true,
    })
}

/// Looks up the session for a raw token. Used by both REST and the gateway.
/// Bot tokens work too, with or without the "Bot " prefix.
pub async fn user_for_token(state: &AppState, token: &str) -> Result<AuthUser, ApiError> {
    let token = token.trim();
    if let Some(bot) = token.strip_prefix("Bot ") {
        return bot_for_token(state, bot.trim()).await;
    }
    if !token.starts_with("phx_") {
        return bot_for_token(state, token).await;
    }
    let hash = token_hash(token);
    let row: Option<(u64, String, Option<String>, bool, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT u.id, u.username, u.staff_rank, u.banned, u.suspended_until FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let Some((id, username, staff_rank, banned, suspended_until)) = row else {
        return Err(ApiError::Unauthorized);
    };
    check_standing(banned, suspended_until)?;
    sqlx::query("UPDATE sessions SET last_used_at = CURRENT_TIMESTAMP(3) WHERE token_hash = ?")
        .bind(&hash)
        .execute(&state.db)
        .await?;
    Ok(AuthUser {
        id,
        username,
        staff_rank,
        token_hash: hash,
        bot: false,
    })
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(ApiError::Unauthorized)?;
        let token = header.strip_prefix("Bearer ").unwrap_or(header).trim();
        user_for_token(state, token).await
    }
}

/// Staff ranks, highest first. See "Platform staff and admin" in the README.
pub const STAFF_RANKS: &[&str] = &[
    "owner",
    "admin",
    "developer",
    "moderator",
    "support",
    "community",
];

pub fn rank_level(rank: &str) -> Option<usize> {
    STAFF_RANKS
        .iter()
        .position(|r| *r == rank)
        .map(|i| STAFF_RANKS.len() - i)
}
