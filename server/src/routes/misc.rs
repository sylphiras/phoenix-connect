use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::ids::as_string;
use crate::state::AppState;
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

pub async fn health(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    sqlx::query("SELECT 1").execute(&state.db).await?;
    Ok(Json(
        json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }),
    ))
}

pub async fn instance(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let (users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({
        "name": state.cfg.server.instance_name,
        "version": env!("CARGO_PKG_VERSION"),
        "registration_open": state.cfg.registration_open(),
        "needs_owner": users == 0,
        "limits": {
            "message_length": state.cfg.limits.message_length,
            "max_upload_mb": state.cfg.storage.max_upload_mb,
            // The most anyone can upload here (Phoenix Plus, or a server with Flares).
            "max_upload_mb_any": if crate::payments::enabled(&state) { crate::payments::max_body_mb(&state.cfg) } else { state.cfg.storage.max_upload_mb },
        },
        "payments": {
            "enabled": crate::payments::enabled(&state),
            "test_mode": crate::payments::test_mode(&state),
        },
        "gifs": {
            "enabled": crate::gifs::enabled(&state),
            "provider": state.cfg.gifs.provider,
        },
    })))
}

#[derive(Deserialize)]
pub struct ReportBody {
    target_type: String,
    #[serde(with = "as_string")]
    target_id: u64,
    reason: String,
    details: Option<String>,
}

const REASONS: &[&str] = &[
    "spam",
    "harassment",
    "hate",
    "violence",
    "self_harm",
    "csam",
    "impersonation",
    "other",
];

pub async fn create_report(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ReportBody>,
) -> ApiResult<Json<Value>> {
    if !["user", "message", "server"].contains(&body.target_type.as_str()) {
        return Err(ApiError::bad(
            "target_type must be user, message or server.",
        ));
    }
    if !REASONS.contains(&body.reason.as_str()) {
        return Err(ApiError::bad(format!(
            "reason must be one of: {}",
            REASONS.join(", ")
        )));
    }
    let id = state.id();
    sqlx::query("INSERT INTO reports (id, reporter_id, target_type, target_id, reason, details) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(id)
        .bind(user.id)
        .bind(&body.target_type)
        .bind(body.target_id)
        .bind(&body.reason)
        .bind(body.details.as_deref().map(|d| d.chars().take(2000).collect::<String>()))
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "id": id.to_string(), "status": "open" })))
}
