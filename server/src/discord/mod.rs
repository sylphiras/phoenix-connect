//! Discord-compatible bot API.
//!
//! Bots written for Discord (discord.js, discord.py, serenity, JDA, ...) can run on Phoenix by
//! pointing their library's API base at `https://your.instance/api` and using a Phoenix bot token.
//! REST lives at `/api/v10` and `/api/v9`, and the gateway at `/discord-gateway`.
//!
//! Every endpoint and gateway feature a bot uses is counted, so the developer portal can show what
//! works and what doesn't (the compatibility checker).

pub mod gateway;
pub mod rest;
pub mod shape;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::routing::any;
use axum::{Json, Router};
use serde_json::{json, Value};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", any(rest::handle))
        .route("/{*path}", any(rest::handle))
}

/// The public WebSocket URL of the Discord-compatible gateway.
pub fn gateway_url(state: &AppState) -> String {
    let base = state.cfg.server.public_url.trim_end_matches('/');
    let ws = base.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
    format!("{ws}/discord-gateway")
}

/// Count one use of an endpoint or gateway feature by a bot. Runs in the background.
pub fn record(state: &AppState, app_id: u64, method: &str, route: &str, supported: bool) {
    let db = state.db.clone();
    let method: String = method.chars().take(12).collect();
    let route: String = route.chars().take(200).collect();
    tokio::spawn(async move {
        let _ = sqlx::query(
            "INSERT INTO compat_usage (application_id, method, route, supported, hits, last_used_at) \
             VALUES (?, ?, ?, ?, 1, CURRENT_TIMESTAMP(3)) \
             ON DUPLICATE KEY UPDATE hits = hits + 1, supported = VALUES(supported), last_used_at = CURRENT_TIMESTAMP(3)",
        )
        .bind(app_id)
        .bind(&method)
        .bind(&route)
        .bind(supported)
        .execute(&db)
        .await;
    });
}

/// GET /api/v1/applications/{id}/compatibility: what this app's bot has used through the
/// Discord-compatible API, and whether Phoenix handled it.
pub async fn report(
    State(state): State<AppState>,
    user: AuthUser,
    Path(app_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let app = crate::routes::apps::manageable(&state, &user, crate::routes::id(&app_id)?).await?;
    type Row = (String, String, bool, u64, chrono::DateTime<chrono::Utc>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT method, route, supported, hits, last_used_at FROM compat_usage WHERE application_id = ? \
         ORDER BY supported, hits DESC LIMIT 500",
    )
    .bind(app.id)
    .fetch_all(&state.db)
    .await?;
    let used: Vec<Value> = rows
        .iter()
        .map(|(m, r, s, h, at)| json!({ "method": m, "route": r, "supported": s, "hits": h, "last_used_at": at }))
        .collect();
    let unsupported = rows.iter().filter(|r| !r.2).count();
    Ok(Json(json!({
        "used": used,
        "total": rows.len(),
        "unsupported": unsupported,
        "score": if rows.is_empty() { Value::Null } else { json!(((rows.len() - unsupported) * 100) / rows.len()) },
        "supported_routes": rest::SUPPORTED,
        "gateway": gateway::SUPPORTED_EVENTS,
    })))
}

/// DELETE /api/v1/applications/{id}/compatibility: start counting again.
pub async fn reset(
    State(state): State<AppState>,
    user: AuthUser,
    Path(app_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let app = crate::routes::apps::manageable(&state, &user, crate::routes::id(&app_id)?).await?;
    sqlx::query("DELETE FROM compat_usage WHERE application_id = ?")
        .bind(app.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/v1/discord-compat: the list of supported endpoints and events, for anyone.
pub async fn supported() -> Json<Value> {
    Json(json!({
        "rest": rest::SUPPORTED,
        "gateway": gateway::SUPPORTED_EVENTS,
        "api_base": "/api/v10",
        "gateway_path": "/discord-gateway",
    }))
}
