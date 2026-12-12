//! The per-server audit log: every moderator and admin action, plus what AutoMod and raid
//! protection did on their own (those have no actor).

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models;
use crate::perms;
use crate::routes::id;
use crate::routes::servers::member_perms;
use crate::state::AppState;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The optional `X-Audit-Log-Reason` header moderators can send with any action.
pub struct Reason(pub Option<String>);

impl FromRequestParts<AppState> for Reason {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        let r = parts
            .headers
            .get("x-audit-log-reason")
            .and_then(|v| v.to_str().ok())
            .map(|s| {
                percent_decode(s)
                    .trim()
                    .chars()
                    .take(512)
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty());
        Ok(Reason(r))
    }
}

/// Header values are ASCII, so clients percent-encode reasons (like Discord's API).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Record an action. Failures are logged, never shown to the user: the action itself succeeded.
pub async fn log(
    state: &AppState,
    server_id: u64,
    actor_id: Option<u64>,
    action: &str,
    target_id: Option<u64>,
    reason: Option<&str>,
    changes: Value,
) {
    let changes = (!changes.is_null()).then(|| changes.to_string());
    if let Err(e) = sqlx::query(
        "INSERT INTO audit_log (id, server_id, actor_id, action, target_id, reason, changes) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(state.id())
    .bind(server_id)
    .bind(actor_id)
    .bind(action)
    .bind(target_id)
    .bind(reason)
    .bind(changes)
    .execute(&state.db)
    .await
    {
        tracing::warn!(error = %e, action, "couldn't write the audit log");
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::opt_string")]
    pub actor_id: Option<u64>,
    pub action: String,
    #[serde(with = "crate::ids::opt_string")]
    pub target_id: Option<u64>,
    pub reason: Option<String>,
    #[serde(skip)]
    pub changes: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct Filter {
    limit: Option<u32>,
    before: Option<String>,
    user_id: Option<String>,
    target_id: Option<String>,
    action: Option<String>,
}

pub async fn entries(state: &AppState, server_id: u64, f: &Filter) -> ApiResult<Vec<Entry>> {
    let mut sql = String::from(
        "SELECT id, actor_id, action, target_id, reason, changes, created_at FROM audit_log WHERE server_id = ?",
    );
    let before = f.before.as_deref().map(id).transpose()?;
    let actor = f.user_id.as_deref().map(id).transpose()?;
    let target = f.target_id.as_deref().map(id).transpose()?;
    if before.is_some() {
        sql.push_str(" AND id < ?");
    }
    if actor.is_some() {
        sql.push_str(" AND actor_id = ?");
    }
    if target.is_some() {
        sql.push_str(" AND target_id = ?");
    }
    if f.action.is_some() {
        sql.push_str(" AND action = ?");
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    let mut q = sqlx::query_as::<_, Entry>(&sql).bind(server_id);
    if let Some(b) = before {
        q = q.bind(b);
    }
    if let Some(a) = actor {
        q = q.bind(a);
    }
    if let Some(t) = target {
        q = q.bind(t);
    }
    if let Some(a) = &f.action {
        q = q.bind(a);
    }
    Ok(q.bind(f.limit.unwrap_or(50).clamp(1, 100))
        .fetch_all(&state.db)
        .await?)
}

/// Entries plus the users they mention, so clients can show names.
pub async fn with_users(state: &AppState, list: Vec<Entry>) -> ApiResult<Value> {
    let mut ids: Vec<u64> = list
        .iter()
        .flat_map(|e| [e.actor_id, e.target_id])
        .flatten()
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut users = Vec::new();
    for uid in ids {
        if let Some(u) = models::load_user(&state.db, uid).await? {
            users.push(u);
        }
    }
    let entries: Vec<Value> = list
        .into_iter()
        .map(|e| {
            let changes = e
                .changes
                .as_deref()
                .and_then(|c| serde_json::from_str::<Value>(c).ok())
                .unwrap_or(Value::Null);
            let mut v = serde_json::to_value(&e).unwrap();
            v["changes"] = changes;
            v
        })
        .collect();
    Ok(json!({ "entries": entries, "users": users }))
}

/// GET /servers/{id}/audit-log
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Query(f): Query<Filter>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::VIEW_AUDIT_LOG,
        "view the audit log",
    )?;
    let list = entries(&state, sid, &f).await?;
    Ok(Json(with_users(&state, list).await?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_reasons() {
        assert_eq!(super::percent_decode("spam%20links"), "spam links");
        assert_eq!(super::percent_decode("caf%C3%A9"), "café");
        assert_eq!(super::percent_decode("100%"), "100%");
        assert_eq!(super::percent_decode("%zz"), "%zz");
    }
}
