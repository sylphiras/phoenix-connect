//! The instance's official account. Staff send announcements and safety notices from the
//! dashboard, and they arrive as a DM from this account, clearly marked as official. Nobody can
//! log in as it, message it, friend it or start a DM with it, so a look-alike account can't fake
//! the badge, and replies can't go anywhere.

use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type};
use crate::state::AppState;
use serde_json::json;

/// Usernames nobody can register or switch to, so nobody can pose as the official account.
pub const RESERVED_USERNAMES: &[&str] = &[
    "phoenix",
    "phoenix_official",
    "phoenix.official",
    "phoenixofficial",
    "phoenix_connect",
    "phoenixconnect",
    "official",
    "system",
];

pub fn reserved_username(u: &str) -> bool {
    RESERVED_USERNAMES.contains(&u)
}

/// The official account's id, if it has been set up.
pub async fn official_id(state: &AppState) -> ApiResult<Option<u64>> {
    let row: Option<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE official LIMIT 1")
        .fetch_optional(&state.db)
        .await?;
    Ok(row.map(|(id,)| id))
}

pub async fn is_official(state: &AppState, user_id: u64) -> ApiResult<bool> {
    let row: Option<(bool,)> = sqlx::query_as("SELECT official FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.is_some_and(|(o,)| o))
}

/// The official account, made the first time it is needed.
pub async fn ensure_account(state: &AppState) -> ApiResult<u64> {
    if let Some(id) = official_id(state).await? {
        return Ok(id);
    }
    let mut username = None;
    for name in ["phoenix", "phoenix_official", "phoenixofficial"] {
        let taken: Option<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
            .bind(name)
            .fetch_optional(&state.db)
            .await?;
        if taken.is_none() {
            username = Some(name.to_string());
            break;
        }
    }
    let id = state.id();
    let username = username.unwrap_or_else(|| format!("phoenix_{}", id % 100_000));
    // "!" is not a password hash, so no password can ever match it.
    sqlx::query(
        "INSERT INTO users (id, username, display_name, email, password_hash, bio, official) VALUES (?, ?, ?, ?, '!', ?, TRUE)",
    )
    .bind(id)
    .bind(&username)
    .bind(&state.cfg.server.instance_name)
    .bind(format!("official+{id}@phoenix.invalid"))
    .bind("The official account of this Phoenix Connect server. We will never ask for your password, two-factor codes, or payment details.")
    .execute(&state.db)
    .await?;
    tracing::info!(%username, "created the official account");
    Ok(id)
}

/// Refuse to let anyone message, friend or DM the official account.
pub async fn refuse_contact(state: &AppState, other: u64) -> ApiResult<()> {
    if is_official(state, other).await? {
        return Err(ApiError::forbidden(
            "This is the official account. It only sends announcements and can't receive messages.",
        ));
    }
    Ok(())
}

/// The DM between the official account and someone, made if needed. Returns (channel, new).
async fn dm_with(state: &AppState, official: u64, user_id: u64) -> ApiResult<(u64, bool)> {
    let existing: Option<(u64,)> = sqlx::query_as(
        "SELECT c.id FROM channels c \
         JOIN channel_recipients a ON a.channel_id = c.id AND a.user_id = ? \
         JOIN channel_recipients b ON b.channel_id = c.id AND b.user_id = ? \
         WHERE c.type = ? LIMIT 1",
    )
    .bind(official)
    .bind(user_id)
    .bind(channel_type::DM)
    .fetch_optional(&state.db)
    .await?;
    if let Some((cid,)) = existing {
        return Ok((cid, false));
    }
    let cid = state.id();
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO channels (id, server_id, type) VALUES (?, NULL, ?)")
        .bind(cid)
        .bind(channel_type::DM)
        .execute(&mut *tx)
        .await?;
    for u in [official, user_id] {
        sqlx::query("INSERT INTO channel_recipients (channel_id, user_id) VALUES (?, ?)")
            .bind(cid)
            .bind(u)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok((cid, true))
}

/// Post one official message into someone's DMs.
pub async fn deliver(state: &AppState, official: u64, user_id: u64, content: &str) -> ApiResult<()> {
    let (cid, new) = dm_with(state, official, user_id).await?;
    let mid = state.id();
    sqlx::query("INSERT INTO messages (id, channel_id, author_id, content) VALUES (?, ?, ?, ?)")
        .bind(mid)
        .bind(cid)
        .bind(official)
        .bind(content)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?")
        .bind(mid)
        .bind(cid)
        .execute(&state.db)
        .await?;
    if new {
        if let Some(ch) = models::load_channel(&state.db, cid).await? {
            state
                .gateway
                .dispatch(Target::Users(vec![user_id]), "CHANNEL_CREATE", &ch);
        }
    }
    if let Some(msg) = models::load_message(state, cid, mid, user_id).await? {
        state
            .gateway
            .dispatch(Target::Users(vec![user_id]), "MESSAGE_CREATE", &msg);
    }
    Ok(())
}

/// Send to everyone, a batch at a time, in the background. Updates the delivered count as it goes.
pub fn deliver_to_everyone(state: AppState, official: u64, record_id: u64, content: String) {
    tokio::spawn(async move {
        let mut after = 0u64;
        let mut delivered = 0u64;
        loop {
            let batch: Vec<(u64,)> = match sqlx::query_as(
                "SELECT id FROM users WHERE id > ? AND NOT official AND NOT banned ORDER BY id LIMIT 200",
            )
            .bind(after)
            .fetch_all(&state.db)
            .await
            {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!("official announcement stopped: {e}");
                    break;
                }
            };
            let Some(&(last,)) = batch.last() else { break };
            after = last;
            for (uid,) in batch {
                match deliver(&state, official, uid, &content).await {
                    Ok(()) => delivered += 1,
                    Err(e) => tracing::warn!(uid, "official announcement not delivered: {e}"),
                }
            }
            let _ = sqlx::query("UPDATE official_messages SET delivered = ? WHERE id = ?")
                .bind(delivered)
                .bind(record_id)
                .execute(&state.db)
                .await;
            tokio::task::yield_now().await;
        }
        tracing::info!(delivered, "official announcement sent");
    });
}

/// What the dashboard shows about the account.
pub async fn summary(state: &AppState) -> ApiResult<serde_json::Value> {
    let account = match official_id(state).await? {
        Some(id) => models::load_user(&state.db, id).await?,
        None => None,
    };
    Ok(json!({ "account": account }))
}
