use super::id;
use super::servers::member_perms;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models;
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};

const CODE_CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";

fn new_code() -> String {
    let mut rng = rand::thread_rng();
    (0..8)
        .map(|_| CODE_CHARS[rng.gen_range(0..CODE_CHARS.len())] as char)
        .collect()
}

type InviteRow = (
    String,
    u64,
    u64,
    u64,
    u32,
    u32,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
);

async fn load(state: &AppState, code: &str) -> ApiResult<Option<InviteRow>> {
    Ok(sqlx::query_as(
        "SELECT code, server_id, channel_id, inviter_id, max_uses, uses, expires_at, created_at FROM invites WHERE code = ?",
    )
    .bind(code)
    .fetch_optional(&state.db)
    .await?)
}

fn usable(r: &InviteRow) -> bool {
    let not_expired = r.6.map(|e| e > Utc::now()).unwrap_or(true);
    let has_uses = r.4 == 0 || r.5 < r.4;
    not_expired && has_uses
}

async fn invite_json(state: &AppState, r: &InviteRow) -> ApiResult<Value> {
    let server = models::load_server(&state.db, r.1).await?;
    let channel = models::load_channel(&state.db, r.2).await?;
    let inviter = models::load_user(&state.db, r.3).await?;
    let (members,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE server_id = ?")
        .bind(r.1)
        .fetch_one(&state.db)
        .await?;
    let online = sqlx::query_as::<_, (u64,)>("SELECT user_id FROM members WHERE server_id = ?")
        .bind(r.1)
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .filter(|(u,)| state.gateway.status_of(*u) != "offline")
        .count();
    Ok(json!({
        "code": r.0,
        "server": server,
        "channel": channel.map(|c| json!({ "id": c.id.to_string(), "name": c.name })),
        "inviter": inviter,
        "max_uses": r.4,
        "uses": r.5,
        "expires_at": r.6,
        "created_at": r.7,
        "member_count": members,
        "online_count": online,
    }))
}

#[derive(Deserialize, Default)]
pub struct CreateInvite {
    /// Seconds until expiry; 0 = never. Default 7 days.
    max_age: Option<i64>,
    /// 0 = unlimited.
    max_uses: Option<u32>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    body: Option<Json<CreateInvite>>,
) -> ApiResult<Json<Value>> {
    let body = body.map(|b| b.0).unwrap_or_default();
    let cid = id(&channel_id)?;
    let (ch, p) = super::channels::visible_channel(&state, cid, user.id).await?;
    let Some(sid) = ch.server_id else {
        return Err(ApiError::bad("DMs don't have invites."));
    };
    perms::require(p, perms::CREATE_INVITE, "create invites")?;
    let max_age = body
        .max_age
        .unwrap_or(7 * 24 * 3600)
        .clamp(0, 30 * 24 * 3600);
    let expires = (max_age > 0).then(|| Utc::now() + Duration::seconds(max_age));
    let mut code = new_code();
    while load(&state, &code).await?.is_some() {
        code = new_code();
    }
    sqlx::query("INSERT INTO invites (code, server_id, channel_id, inviter_id, max_uses, expires_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(&code)
        .bind(sid)
        .bind(cid)
        .bind(user.id)
        .bind(body.max_uses.unwrap_or(0).min(1000))
        .bind(expires)
        .execute(&state.db)
        .await?;
    let r = load(&state, &code)
        .await?
        .ok_or(ApiError::NotFound("Invite"))?;
    Ok(Json(invite_json(&state, &r).await?))
}

/// Preview an invite. Works without logging in so the invite page can show the server.
pub async fn get(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let r = load(&state, &code)
        .await?
        .filter(usable)
        .ok_or(ApiError::NotFound("Invite"))?;
    Ok(Json(invite_json(&state, &r).await?))
}

pub async fn accept(
    State(state): State<AppState>,
    user: AuthUser,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let r = load(&state, &code)
        .await?
        .filter(usable)
        .ok_or(ApiError::NotFound("Invite"))?;
    let sid = r.1;
    if models::load_member(&state.db, sid, user.id)
        .await?
        .is_none()
    {
        let (joined,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE user_id = ?")
            .bind(user.id)
            .fetch_one(&state.db)
            .await?;
        if joined >= state.cfg.limits.max_servers_per_user {
            return Err(ApiError::forbidden(format!(
                "You can be in up to {} servers.",
                state.cfg.limits.max_servers_per_user
            )));
        }
        // Count the use atomically so max_uses can't be exceeded by racing joins.
        let used = sqlx::query("UPDATE invites SET uses = uses + 1 WHERE code = ? AND (max_uses = 0 OR uses < max_uses)")
            .bind(&code)
            .execute(&state.db)
            .await?
            .rows_affected();
        if used == 0 {
            return Err(ApiError::NotFound("Invite"));
        }
        sqlx::query("INSERT INTO members (server_id, user_id) VALUES (?, ?)")
            .bind(sid)
            .bind(user.id)
            .execute(&state.db)
            .await?;
        let member = models::load_member(&state.db, sid, user.id).await?;
        state
            .gateway
            .dispatch(Target::Server(sid), "MEMBER_ADD", &member);
        let payload = server_payload(&state, sid, user.id)
            .await?
            .ok_or(ApiError::NotFound("Server"))?;
        state
            .gateway
            .dispatch(Target::Users(vec![user.id]), "SERVER_CREATE", &payload);
        return Ok(Json(payload));
    }
    Ok(Json(
        server_payload(&state, sid, user.id)
            .await?
            .ok_or(ApiError::NotFound("Server"))?,
    ))
}

pub async fn revoke(
    State(state): State<AppState>,
    user: AuthUser,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let r = load(&state, &code)
        .await?
        .ok_or(ApiError::NotFound("Invite"))?;
    if r.3 != user.id {
        perms::require(
            member_perms(&state, r.1, user.id).await?,
            perms::MANAGE_SERVER,
            "manage invites",
        )?;
    }
    sqlx::query("DELETE FROM invites WHERE code = ?")
        .bind(&code)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_for_server(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::MANAGE_SERVER,
        "manage invites",
    )?;
    let rows: Vec<InviteRow> = sqlx::query_as(
        "SELECT code, server_id, channel_id, inviter_id, max_uses, uses, expires_at, created_at FROM invites WHERE server_id = ? ORDER BY created_at DESC",
    )
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for r in rows.iter().filter(|r| usable(r)) {
        out.push(invite_json(&state, r).await?);
    }
    Ok(Json(out))
}
