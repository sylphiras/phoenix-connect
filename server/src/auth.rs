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

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: u64,
    pub username: String,
    #[allow(dead_code)] // for the staff dashboard (phase 3)
    pub staff_rank: Option<String>,
    pub token_hash: Vec<u8>,
}

/// Looks up the session for a raw token. Used by both REST and the gateway.
pub async fn user_for_token(state: &AppState, token: &str) -> Result<AuthUser, ApiError> {
    let hash = token_hash(token);
    let row: Option<(u64, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT u.id, u.username, u.staff_rank, u.banned FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let Some((id, username, staff_rank, banned)) = row else {
        return Err(ApiError::Unauthorized);
    };
    if banned {
        return Err(ApiError::forbidden("This account is banned."));
    }
    sqlx::query("UPDATE sessions SET last_used_at = CURRENT_TIMESTAMP(3) WHERE token_hash = ?")
        .bind(&hash)
        .execute(&state.db)
        .await?;
    Ok(AuthUser {
        id,
        username,
        staff_rank,
        token_hash: hash,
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
