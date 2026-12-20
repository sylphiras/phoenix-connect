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

/// A normal invite, or a Flare Level 3 server's custom invite link. The bool is true for custom links.
async fn load_any(state: &AppState, code: &str) -> ApiResult<Option<(InviteRow, bool)>> {
    if let Some(r) = load(state, code).await? {
        return Ok(Some((r, false)));
    }
    let row: Option<(u64, u64, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, owner_id, created_at FROM servers WHERE vanity_code = ?")
            .bind(code.to_lowercase())
            .fetch_optional(&state.db)
            .await?;
    let Some((sid, owner, created)) = row else { return Ok(None) };
    if !crate::flares::perks_for(state, sid).await.vanity_url {
        return Ok(None);
    }
    // Land in the welcome channel, or else the first text channel.
    let ch: Option<(u64,)> = sqlx::query_as(
        "SELECT id FROM channels WHERE server_id = ? AND type = 0 ORDER BY id = (SELECT system_channel_id FROM servers WHERE id = ?) DESC, position, id LIMIT 1",
    )
    .bind(sid)
    .bind(sid)
    .fetch_optional(&state.db)
    .await?;
    let Some((cid,)) = ch else { return Ok(None) };
    Ok(Some(((code.to_lowercase(), sid, cid, owner, 0, 0, None, created), true)))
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
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "invite_create",
        None,
        None,
        json!({ "code": r.0 }),
    )
    .await;
    Ok(Json(invite_json(&state, &r).await?))
}

/// Preview an invite. Works without logging in so the invite page can show the server.
pub async fn get(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let (r, vanity) = load_any(&state, &code)
        .await?
        .filter(|(r, _)| usable(r))
        .ok_or(ApiError::NotFound("Invite"))?;
    let mut v = invite_json(&state, &r).await?;
    v["vanity"] = json!(vanity);
    Ok(Json(v))
}

pub async fn accept(
    State(state): State<AppState>,
    user: AuthUser,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let (r, vanity) = load_any(&state, &code)
        .await?
        .filter(|(r, _)| usable(r))
        .ok_or(ApiError::NotFound("Invite"))?;
    let sid = r.1;
    Ok(Json(join(&state, sid, user.id, (!vanity).then_some(code.as_str())).await?))
}

/// Join a server (through an invite, or from discovery), or return it if already a member.
pub async fn join(
    state: &AppState,
    sid: u64,
    user_id: u64,
    invite_code: Option<&str>,
) -> ApiResult<Value> {
    if models::load_member(&state.db, sid, user_id)
        .await?
        .is_none()
    {
        let (joined,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE user_id = ?")
            .bind(user_id)
            .fetch_one(&state.db)
            .await?;
        check_join_rules(state, sid, user_id).await?;
        let max = crate::payments::max_servers(state, user_id).await;
        if joined >= max {
            return Err(ApiError::forbidden(format!("You can be in up to {max} servers.")));
        }
        if let Some(code) = invite_code {
            // Count the use atomically so max_uses can't be exceeded by racing joins.
            let used = sqlx::query("UPDATE invites SET uses = uses + 1 WHERE code = ? AND (max_uses = 0 OR uses < max_uses)")
                .bind(code)
                .execute(&state.db)
                .await?
                .rows_affected();
            if used == 0 {
                return Err(ApiError::NotFound("Invite"));
            }
        }
        let server = models::load_server(&state.db, sid)
            .await?
            .ok_or(ApiError::NotFound("Server"))?;
        let screening = crate::routes::community::screening_on(&server);
        let onboarding = crate::routes::onboarding::onboarding_on(&server);
        sqlx::query("INSERT INTO members (server_id, user_id, pending, rules_accepted, onboarded) VALUES (?, ?, ?, ?, ?)")
            .bind(sid)
            .bind(user_id)
            .bind(screening || onboarding)
            .bind(!screening)
            .bind(!onboarding)
            .execute(&state.db)
            .await?;
        let member = models::load_member(&state.db, sid, user_id).await?;
        state
            .gateway
            .dispatch(Target::Server(sid), "MEMBER_ADD", &member);
        detect_raid(state, sid, user_id).await;
        crate::routes::community::join_message(state, &server, user_id).await;
        let payload = server_payload(state, sid, user_id)
            .await?
            .ok_or(ApiError::NotFound("Server"))?;
        state
            .gateway
            .dispatch(Target::Users(vec![user_id]), "SERVER_CREATE", &payload);
        return Ok(payload);
    }
    server_payload(state, sid, user_id)
        .await?
        .ok_or(ApiError::NotFound("Server"))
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
    crate::audit::log(
        &state,
        r.1,
        Some(user.id),
        "invite_delete",
        None,
        None,
        json!({ "code": code }),
    )
    .await;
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

/// Raid protection: this many joins inside the window pauses joins for a while.
const RAID_JOINS: i64 = 10;
const RAID_WINDOW_SECS: i64 = 60;
const RAID_PAUSE_MINUTES: i64 = 15;

/// Bans, paused joins, and the server's verification level.
async fn check_join_rules(state: &AppState, sid: u64, user_id: u64) -> ApiResult<()> {
    if crate::routes::moderation::is_banned(state, sid, user_id).await? {
        return Err(ApiError::forbidden("You're banned from this server."));
    }
    let server = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    if server.joins_paused_until.is_some() {
        return Err(ApiError::forbidden(
            "This server has paused new joins for now. Try again later.",
        ));
    }
    if server.verification_level >= 1 {
        let (age,): (i64,) = sqlx::query_as(
            "SELECT TIMESTAMPDIFF(SECOND, created_at, CURRENT_TIMESTAMP(3)) FROM users WHERE id = ?",
        )
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
        if age < 5 * 60 {
            return Err(ApiError::forbidden(
                "This server only lets in accounts that are at least 5 minutes old. Try again in a few minutes.",
            ));
        }
    }
    if server.verification_level >= 3 {
        let me = models::load_me(&state.db, user_id).await?;
        if !me.mfa_enabled {
            return Err(ApiError::forbidden(
                "This server needs 2FA on your account. Turn it on in your settings first.",
            ));
        }
    }
    Ok(())
}

async fn detect_raid(state: &AppState, sid: u64, user_id: u64) {
    let Ok(Some(server)) = models::load_server(&state.db, sid).await else {
        return;
    };
    if !server.raid_protection || server.joins_paused_until.is_some() {
        return;
    }
    let recent: Result<(i64,), _> = sqlx::query_as(
        "SELECT COUNT(*) FROM members WHERE server_id = ? AND joined_at > (CURRENT_TIMESTAMP(3) - INTERVAL ? SECOND)",
    )
    .bind(sid)
    .bind(RAID_WINDOW_SECS)
    .fetch_one(&state.db)
    .await;
    let Ok((n,)) = recent else { return };
    if n < RAID_JOINS {
        return;
    }
    let until = chrono::Utc::now() + Duration::minutes(RAID_PAUSE_MINUTES);
    if sqlx::query("UPDATE servers SET joins_paused_until = ? WHERE id = ?")
        .bind(until)
        .bind(sid)
        .execute(&state.db)
        .await
        .is_err()
    {
        return;
    }
    let details = json!({ "joins": n, "window_seconds": RAID_WINDOW_SECS, "paused_until": until, "rule_name": "Raid protection" });
    crate::audit::log(
        state,
        sid,
        None,
        "raid_detected",
        None,
        Some("Raid protection"),
        details.clone(),
    )
    .await;
    crate::automod::alert(
        state,
        sid,
        user_id,
        &format!("Raid protection: {n} people joined in the last minute, so new joins are paused for {RAID_PAUSE_MINUTES} minutes. Moderators can resume joins in Server Settings."),
        details,
    )
    .await;
    if let Ok(Some(s)) = models::load_server(&state.db, sid).await {
        state
            .gateway
            .dispatch(Target::Server(sid), "SERVER_UPDATE", &s);
    }
}
