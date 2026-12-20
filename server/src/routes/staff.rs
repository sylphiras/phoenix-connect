//! The owner and staff dashboard (`/api/v1/staff/...`): instance stats, user and server lookup,
//! bans and suspensions, badges and staff ranks, the report queue, content takedowns, the staff
//! audit log, and system health. Each staff rank only gets the tools it needs; see [`can`].

use super::id;
use crate::admin::{GRANTABLE_BADGES, LOCKED_BADGES, STAFF_BADGES};
use crate::auth::{rank_level, AuthUser, STAFF_RANKS};
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::ids::{as_string, opt_string};
use crate::models;
use crate::state::AppState;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::Json;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Call once at startup so uptime counts from then.
pub fn mark_started() {
    LazyLock::force(&STARTED);
}

/// What a staff member can do in the dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Perm {
    ViewUsers,
    ModerateUsers,
    ResetMfa,
    GiveBadges,
    GiveStaffBadges,
    ManageStaff,
    ViewServers,
    ManageDiscovery,
    DeleteServers,
    ViewReports,
    HandleReports,
    RemoveContent,
    ViewAudit,
    ViewSystem,
    /// Send DMs as the official account.
    SendOfficial,
    /// Sales, subscriptions, refunds and payouts (owner and admins).
    ViewRevenue,
    /// The Phoenix Shop catalog, giving Plus or Flares, and approving payouts.
    ManageRevenue,
}

const ALL_PERMS: &[Perm] = &[
    Perm::ViewUsers,
    Perm::ModerateUsers,
    Perm::ResetMfa,
    Perm::GiveBadges,
    Perm::GiveStaffBadges,
    Perm::ManageStaff,
    Perm::ViewServers,
    Perm::ManageDiscovery,
    Perm::DeleteServers,
    Perm::ViewReports,
    Perm::HandleReports,
    Perm::RemoveContent,
    Perm::ViewAudit,
    Perm::ViewSystem,
    Perm::SendOfficial,
    Perm::ViewRevenue,
    Perm::ManageRevenue,
];

/// Least privilege, following "Platform staff and admin" in the README.
pub fn can(rank: &str, perm: Perm) -> bool {
    use Perm::*;
    match rank {
        "owner" | "admin" => true,
        "moderator" => matches!(
            perm,
            ViewUsers
                | ModerateUsers
                | ViewServers
                | ManageDiscovery
                | ViewReports
                | HandleReports
                | RemoveContent
        ),
        "support" => matches!(perm, ViewUsers | ResetMfa | ViewServers | ViewReports),
        "developer" => matches!(perm, ViewServers | ViewSystem),
        "community" => matches!(perm, ViewUsers | GiveBadges | ViewServers | ManageDiscovery),
        _ => false,
    }
}

/// The staff badge that goes with each rank (the Owner shows Founder instead).
fn rank_badge(rank: &str) -> Option<&'static str> {
    match rank {
        "admin" => Some("staff"),
        "developer" => Some("developer"),
        "moderator" => Some("moderator"),
        "support" => Some("support"),
        "community" => Some("community_team"),
        _ => None,
    }
}

/// A signed-in staff member, for every dashboard route.
pub struct Staff {
    pub user: AuthUser,
    pub rank: String,
    pub level: usize,
    pub ip: Option<String>,
}

impl Staff {
    pub(crate) fn require(&self, perm: Perm) -> ApiResult<()> {
        if can(&self.rank, perm) {
            Ok(())
        } else {
            Err(ApiError::forbidden("Your staff rank can't do that."))
        }
    }

    /// Staff can't act on themselves or anyone at or above their own rank (the Owner is above all).
    fn check_target(&self, target_id: u64, target_rank: Option<&str>, what: &str) -> ApiResult<()> {
        if target_id == self.user.id {
            return Err(ApiError::bad(format!("You can't {what} yourself.")));
        }
        if target_rank == Some("owner") {
            return Err(ApiError::forbidden(format!("You can't {what} the Owner.")));
        }
        let theirs = target_rank.and_then(rank_level).unwrap_or(0);
        if self.rank != "owner" && theirs >= self.level {
            return Err(ApiError::forbidden(format!(
                "You can only {what} people below your staff rank."
            )));
        }
        Ok(())
    }

    /// SQL that limits audit entries (table alias `l`) to what this person may see: the Owner sees
    /// everything; everyone else sees their own actions and those of lower ranks.
    fn audit_visibility(&self) -> String {
        if self.rank == "owner" {
            return "TRUE".into();
        }
        let below: Vec<String> = STAFF_RANKS
            .iter()
            .filter(|r| rank_level(r).unwrap_or(0) < self.level)
            .map(|r| format!("'{r}'"))
            .collect();
        let list = if below.is_empty() {
            "''".to_string()
        } else {
            below.join(",")
        };
        format!(
            "(l.actor_id = {} OR l.actor_rank IN ({list}))",
            self.user.id
        )
    }
}

impl FromRequestParts<AppState> for Staff {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        let Some(rank) = user.staff_rank.clone() else {
            return Err(ApiError::forbidden(
                "The dashboard is for Phoenix staff only.",
            ));
        };
        let Some(level) = rank_level(&rank) else {
            return Err(ApiError::forbidden(
                "The dashboard is for Phoenix staff only.",
            ));
        };
        let header = |name: &str| {
            parts
                .headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|s| {
                    s.split(',')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(64)
                        .collect::<String>()
                })
                .filter(|s| !s.is_empty())
        };
        let ip = header("x-forwarded-for").or_else(|| header("x-real-ip"));
        Ok(Staff {
            user,
            rank,
            level,
            ip,
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn log(
    state: &AppState,
    staff: &Staff,
    action: &str,
    target_user: Option<u64>,
    target_server: Option<u64>,
    details: impl Into<String>,
    reason: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO staff_audit_log (id, actor_id, actor_rank, action, target_user_id, target_server_id, details, reason, ip) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(state.id())
    .bind(staff.user.id)
    .bind(&staff.rank)
    .bind(action)
    .bind(target_user)
    .bind(target_server)
    .bind(details.into())
    .bind(reason)
    .bind(&staff.ip)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Serious actions need a reason, which goes in the audit log.
fn need_reason(reason: &Option<String>) -> ApiResult<String> {
    let r = reason.as_deref().unwrap_or("").trim();
    if r.is_empty() {
        return Err(ApiError::bad(
            "Give a reason. It goes in the staff audit log.",
        ));
    }
    Ok(r.chars().take(512).collect())
}

fn clean(reason: &Option<String>) -> Option<String> {
    reason
        .as_deref()
        .map(|r| r.trim().chars().take(512).collect::<String>())
        .filter(|r| !r.is_empty())
}

/// Sign someone out of every device and close their live connections.
async fn sign_out_everywhere(state: &AppState, user_id: u64) -> ApiResult<()> {
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "SESSION_INVALIDATE",
        json!({}),
    );
    crate::voice::disconnect(state, user_id, None).await;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Who am I

/// GET /staff/@me: your rank and which dashboard tools you have.
pub async fn me(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    let (mfa,): (bool,) = sqlx::query_as("SELECT totp_enabled FROM users WHERE id = ?")
        .bind(staff.user.id)
        .fetch_one(&state.db)
        .await?;
    let perms: Vec<Perm> = ALL_PERMS
        .iter()
        .copied()
        .filter(|p| can(&staff.rank, *p))
        .collect();
    Ok(Json(json!({
        "rank": staff.rank,
        "permissions": perms,
        "mfa_enabled": mfa,
        "ranks": STAFF_RANKS,
        "grantable_badges": GRANTABLE_BADGES,
        "staff_badges": STAFF_BADGES,
        "instance_name": state.cfg.server.instance_name,
    })))
}

// ---------------------------------------------------------------------------------------------
// Overview

async fn count(state: &AppState, sql: &str) -> ApiResult<i64> {
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(&state.db).await?;
    Ok(n)
}

/// Counts per day for the last `days` days, oldest first, with empty days filled in.
async fn per_day(state: &AppState, table: &str, days: i64) -> ApiResult<Vec<Value>> {
    let rows: Vec<(NaiveDate, i64)> = sqlx::query_as(&format!(
        "SELECT DATE(created_at) AS d, COUNT(*) FROM {table} WHERE created_at >= UTC_DATE() - INTERVAL {} DAY GROUP BY d",
        days - 1
    ))
    .fetch_all(&state.db)
    .await?;
    let map: HashMap<NaiveDate, i64> = rows.into_iter().collect();
    let today = Utc::now().date_naive();
    Ok((0..days)
        .rev()
        .map(|i| {
            let d = today - Duration::days(i);
            json!({ "date": d.to_string(), "count": map.get(&d).copied().unwrap_or(0) })
        })
        .collect())
}

/// GET /staff/stats: the numbers on the overview page.
pub async fn stats(State(state): State<AppState>, _staff: Staff) -> ApiResult<Json<Value>> {
    let s = &state;
    Ok(Json(json!({
        "users": {
            "total": count(s, "SELECT COUNT(*) FROM users").await?,
            "new_24h": count(s, "SELECT COUNT(*) FROM users WHERE created_at >= UTC_TIMESTAMP() - INTERVAL 1 DAY").await?,
            "new_7d": count(s, "SELECT COUNT(*) FROM users WHERE created_at >= UTC_TIMESTAMP() - INTERVAL 7 DAY").await?,
            "banned": count(s, "SELECT COUNT(*) FROM users WHERE banned").await?,
            "suspended": count(s, "SELECT COUNT(*) FROM users WHERE suspended_until > UTC_TIMESTAMP()").await?,
            "staff": count(s, "SELECT COUNT(*) FROM users WHERE staff_rank IS NOT NULL").await?,
            "online": state.gateway.online_count(),
        },
        "servers": {
            "total": count(s, "SELECT COUNT(*) FROM servers").await?,
            "new_7d": count(s, "SELECT COUNT(*) FROM servers WHERE created_at >= UTC_TIMESTAMP() - INTERVAL 7 DAY").await?,
            "discoverable": count(s, "SELECT COUNT(*) FROM servers WHERE discoverable").await?,
        },
        "messages": {
            "total": count(s, "SELECT COUNT(*) FROM messages").await?,
            "last_24h": count(s, "SELECT COUNT(*) FROM messages WHERE created_at >= UTC_TIMESTAMP() - INTERVAL 1 DAY").await?,
        },
        "reports": {
            "open": count(s, "SELECT COUNT(*) FROM reports WHERE status = 'open'").await?,
            "unclaimed": count(s, "SELECT COUNT(*) FROM reports WHERE status = 'open' AND assigned_to IS NULL").await?,
            "resolved_7d": count(s, "SELECT COUNT(*) FROM reports WHERE status <> 'open' AND resolved_at >= UTC_TIMESTAMP() - INTERVAL 7 DAY").await?,
        },
        "signups_by_day": per_day(s, "users", 14).await?,
        "messages_by_day": per_day(s, "messages", 14).await?,
    })))
}

// ---------------------------------------------------------------------------------------------
// Users

#[derive(Serialize, FromRow)]
pub struct UserRow {
    #[serde(with = "as_string")]
    id: u64,
    username: String,
    display_name: Option<String>,
    avatar_url: Option<String>,
    email: String,
    staff_rank: Option<String>,
    banned: bool,
    ban_reason: Option<String>,
    suspended_until: Option<DateTime<Utc>>,
    #[sqlx(rename = "totp_enabled")]
    mfa_enabled: bool,
    created_at: DateTime<Utc>,
    #[sqlx(skip)]
    online: bool,
}

const USER_ROW_COLS: &str = "id, username, display_name, avatar_url, email, staff_rank, banned, ban_reason, suspended_until, totp_enabled, created_at";

#[derive(Deserialize)]
pub struct UserQuery {
    q: Option<String>,
    /// all, banned, suspended, staff, no_mfa
    filter: Option<String>,
    before: Option<String>,
    limit: Option<u32>,
}

/// GET /staff/users?q=&filter=&before=: search by username, display name, email or id.
pub async fn users(
    State(state): State<AppState>,
    staff: Staff,
    Query(q): Query<UserQuery>,
) -> ApiResult<Json<Vec<UserRow>>> {
    staff.require(Perm::ViewUsers)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let mut sql = format!("SELECT {USER_ROW_COLS} FROM users WHERE TRUE");
    let term = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if term.is_some() {
        sql.push_str(
            " AND (username LIKE ? OR display_name LIKE ? OR email LIKE ? OR CAST(id AS CHAR) = ?)",
        );
    }
    match q.filter.as_deref() {
        Some("banned") => sql.push_str(" AND banned"),
        Some("suspended") => sql.push_str(" AND suspended_until > UTC_TIMESTAMP()"),
        Some("staff") => sql.push_str(" AND staff_rank IS NOT NULL"),
        Some("no_mfa") => sql.push_str(" AND NOT totp_enabled"),
        _ => {}
    }
    let before = q.before.as_deref().map(id).transpose()?;
    if before.is_some() {
        sql.push_str(" AND id < ?");
    }
    sql.push_str(" ORDER BY id DESC LIMIT ?");
    let mut query = sqlx::query_as::<_, UserRow>(&sql);
    if let Some(t) = term {
        let like = format!(
            "%{}%",
            t.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        query = query
            .bind(like.clone())
            .bind(like.clone())
            .bind(like)
            .bind(t.to_string());
    }
    if let Some(b) = before {
        query = query.bind(b);
    }
    let mut rows = query.bind(limit).fetch_all(&state.db).await?;
    for r in &mut rows {
        r.online = state.gateway.is_connected(r.id);
    }
    Ok(Json(rows))
}

async fn load_user_row(state: &AppState, user_id: u64) -> ApiResult<UserRow> {
    let mut row: UserRow =
        sqlx::query_as(&format!("SELECT {USER_ROW_COLS} FROM users WHERE id = ?"))
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound("User"))?;
    row.online = state.gateway.is_connected(user_id);
    Ok(row)
}

#[derive(Serialize, FromRow)]
pub struct AuditRow {
    #[serde(with = "as_string")]
    id: u64,
    #[serde(with = "opt_string")]
    actor_id: Option<u64>,
    actor_username: Option<String>,
    actor_rank: Option<String>,
    action: String,
    #[serde(with = "opt_string")]
    target_user_id: Option<u64>,
    target_username: Option<String>,
    #[serde(with = "opt_string")]
    target_server_id: Option<u64>,
    target_server_name: Option<String>,
    details: Option<String>,
    reason: Option<String>,
    ip: Option<String>,
    created_at: DateTime<Utc>,
}

const AUDIT_SELECT: &str = "SELECT l.id, l.actor_id, a.username AS actor_username, l.actor_rank, l.action, l.target_user_id, t.username AS target_username, l.target_server_id, s.name AS target_server_name, l.details, l.reason, l.ip, l.created_at FROM staff_audit_log l LEFT JOIN users a ON a.id = l.actor_id LEFT JOIN users t ON t.id = l.target_user_id LEFT JOIN servers s ON s.id = l.target_server_id";

/// GET /staff/users/{id}: everything staff need to help or act on an account.
pub async fn user(
    State(state): State<AppState>,
    staff: Staff,
    Path(user_id): Path<String>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewUsers)?;
    let uid = id(&user_id)?;
    let row = load_user_row(&state, uid).await?;
    let badges = models::load_badges(&state.db, uid).await?;
    let servers: Vec<(u64, String, Option<String>, u64)> = sqlx::query_as(
        "SELECT s.id, s.name, s.icon_url, s.owner_id FROM members m JOIN servers s ON s.id = m.server_id WHERE m.user_id = ? ORDER BY s.name LIMIT 100",
    )
    .bind(uid)
    .fetch_all(&state.db)
    .await?;
    let (sessions, last_seen): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT COUNT(*), MAX(last_used_at) FROM sessions WHERE user_id = ?")
            .bind(uid)
            .fetch_one(&state.db)
            .await?;
    let (reports_against,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM reports r LEFT JOIN messages m ON r.target_type = 'message' AND m.id = r.target_id WHERE (r.target_type = 'user' AND r.target_id = ?) OR m.author_id = ?",
    )
    .bind(uid)
    .bind(uid)
    .fetch_one(&state.db)
    .await?;
    let (reports_made,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM reports WHERE reporter_id = ?")
            .bind(uid)
            .fetch_one(&state.db)
            .await?;
    let (messages,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM messages WHERE author_id = ?")
        .bind(uid)
        .fetch_one(&state.db)
        .await?;
    let history: Vec<AuditRow> = sqlx::query_as(&format!(
        "{AUDIT_SELECT} WHERE l.target_user_id = ? AND {} ORDER BY l.id DESC LIMIT 50",
        staff.audit_visibility()
    ))
    .bind(uid)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({
        "user": row,
        "badges": badges,
        "servers": servers.into_iter().map(|(id, name, icon, owner)| json!({
            "id": id.to_string(), "name": name, "icon_url": icon, "owner": owner == uid,
        })).collect::<Vec<_>>(),
        "sessions": sessions,
        "last_seen": last_seen,
        "messages": messages,
        "reports_against": reports_against,
        "reports_made": reports_made,
        "history": history,
    })))
}

#[derive(Deserialize)]
pub struct ActionBody {
    reason: Option<String>,
    /// For suspensions.
    hours: Option<u32>,
}

async fn target_rank(state: &AppState, uid: u64) -> ApiResult<(String, Option<String>)> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT username, staff_rank FROM users WHERE id = ?")
            .bind(uid)
            .fetch_optional(&state.db)
            .await?;
    row.ok_or(ApiError::NotFound("User"))
}

/// POST /staff/users/{id}/{action}: ban, unban, suspend, unsuspend, sign-out, reset-2fa.
pub async fn user_action(
    State(state): State<AppState>,
    staff: Staff,
    Path((user_id, action)): Path<(String, String)>,
    Json(body): Json<ActionBody>,
) -> ApiResult<Json<Value>> {
    let uid = id(&user_id)?;
    let (username, rank) = target_rank(&state, uid).await?;
    match action.as_str() {
        "ban" => {
            staff.require(Perm::ModerateUsers)?;
            staff.check_target(uid, rank.as_deref(), "ban")?;
            let reason = need_reason(&body.reason)?;
            sqlx::query("UPDATE users SET banned = TRUE, ban_reason = ?, suspended_until = NULL WHERE id = ?")
                .bind(&reason)
                .bind(uid)
                .execute(&state.db)
                .await?;
            sign_out_everywhere(&state, uid).await?;
            log(
                &state,
                &staff,
                "user_ban",
                Some(uid),
                None,
                "Platform ban",
                Some(&reason),
            )
            .await?;
        }
        "unban" => {
            staff.require(Perm::ModerateUsers)?;
            staff.check_target(uid, rank.as_deref(), "unban")?;
            sqlx::query("UPDATE users SET banned = FALSE, ban_reason = NULL WHERE id = ?")
                .bind(uid)
                .execute(&state.db)
                .await?;
            log(
                &state,
                &staff,
                "user_unban",
                Some(uid),
                None,
                "Platform unban",
                clean(&body.reason).as_deref(),
            )
            .await?;
        }
        "suspend" => {
            staff.require(Perm::ModerateUsers)?;
            staff.check_target(uid, rank.as_deref(), "suspend")?;
            let reason = need_reason(&body.reason)?;
            let hours = body.hours.unwrap_or(24).clamp(1, 24 * 365);
            let until = Utc::now() + Duration::hours(hours as i64);
            sqlx::query("UPDATE users SET suspended_until = ?, ban_reason = ? WHERE id = ?")
                .bind(until)
                .bind(&reason)
                .bind(uid)
                .execute(&state.db)
                .await?;
            sign_out_everywhere(&state, uid).await?;
            log(
                &state,
                &staff,
                "user_suspend",
                Some(uid),
                None,
                format!("Suspended for {hours} h"),
                Some(&reason),
            )
            .await?;
        }
        "unsuspend" => {
            staff.require(Perm::ModerateUsers)?;
            staff.check_target(uid, rank.as_deref(), "lift a suspension on")?;
            sqlx::query("UPDATE users SET suspended_until = NULL, ban_reason = IF(banned, ban_reason, NULL) WHERE id = ?")
                .bind(uid)
                .execute(&state.db)
                .await?;
            log(
                &state,
                &staff,
                "user_unsuspend",
                Some(uid),
                None,
                "Suspension lifted",
                clean(&body.reason).as_deref(),
            )
            .await?;
        }
        "sign-out" => {
            if !can(&staff.rank, Perm::ModerateUsers) && !can(&staff.rank, Perm::ResetMfa) {
                staff.require(Perm::ModerateUsers)?;
            }
            staff.check_target(uid, rank.as_deref(), "sign out")?;
            sign_out_everywhere(&state, uid).await?;
            log(
                &state,
                &staff,
                "user_sign_out",
                Some(uid),
                None,
                "Signed out everywhere",
                clean(&body.reason).as_deref(),
            )
            .await?;
        }
        "reset-2fa" => {
            staff.require(Perm::ResetMfa)?;
            staff.check_target(uid, rank.as_deref(), "reset two-factor for")?;
            let reason = need_reason(&body.reason)?;
            sqlx::query("UPDATE users SET totp_enabled = FALSE, totp_secret = NULL WHERE id = ?")
                .bind(uid)
                .execute(&state.db)
                .await?;
            log(
                &state,
                &staff,
                "user_reset_2fa",
                Some(uid),
                None,
                "Two-factor reset",
                Some(&reason),
            )
            .await?;
        }
        _ => return Err(ApiError::NotFound("Action")),
    }
    let _ = username;
    Ok(Json(json!({ "user": load_user_row(&state, uid).await? })))
}

#[derive(Deserialize)]
pub struct BadgeBody {
    tier: Option<String>,
}

/// PUT /staff/users/{id}/badges/{badge}
pub async fn give_badge(
    State(state): State<AppState>,
    staff: Staff,
    Path((user_id, badge)): Path<(String, String)>,
    body: Option<Json<BadgeBody>>,
) -> ApiResult<Json<Value>> {
    let uid = id(&user_id)?;
    let badge = badge.to_lowercase().replace('-', "_");
    let (_, rank) = target_rank(&state, uid).await?;
    let tier = body.and_then(|b| b.0.tier).filter(|t| !t.is_empty());
    if LOCKED_BADGES.contains(&badge.as_str()) {
        return Err(ApiError::bad(
            "That badge is earned automatically and can't be given by hand.",
        ));
    }
    if STAFF_BADGES.contains(&badge.as_str()) {
        staff.require(Perm::GiveStaffBadges)?;
        if rank.is_none() {
            return Err(ApiError::bad(
                "Staff badges only go to staff accounts. Give them a staff rank first.",
            ));
        }
    } else if GRANTABLE_BADGES.contains(&badge.as_str()) {
        staff.require(Perm::GiveBadges)?;
    } else {
        return Err(ApiError::bad("Unknown badge."));
    }
    if badge == "bug_hunter" {
        if let Some(t) = &tier {
            if !["bronze", "silver", "gold"].contains(&t.as_str()) {
                return Err(ApiError::bad(
                    "Bug Hunter tiers are bronze, silver and gold.",
                ));
            }
        }
    }
    sqlx::query("INSERT INTO badges (user_id, badge, tier, granted_by) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE tier = VALUES(tier), granted_by = VALUES(granted_by)")
        .bind(uid)
        .bind(&badge)
        .bind(&tier)
        .bind(staff.user.id)
        .execute(&state.db)
        .await?;
    let details = format!(
        "{badge}{}",
        tier.map(|t| format!(" ({t})")).unwrap_or_default()
    );
    log(&state, &staff, "badge_give", Some(uid), None, details, None).await?;
    Ok(Json(
        json!({ "badges": models::load_badges(&state.db, uid).await? }),
    ))
}

/// DELETE /staff/users/{id}/badges/{badge}
pub async fn remove_badge(
    State(state): State<AppState>,
    staff: Staff,
    Path((user_id, badge)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let uid = id(&user_id)?;
    let badge = badge.to_lowercase().replace('-', "_");
    target_rank(&state, uid).await?;
    if badge == "founder" {
        return Err(ApiError::bad("The Founder badge can't be removed."));
    }
    if STAFF_BADGES.contains(&badge.as_str()) || LOCKED_BADGES.contains(&badge.as_str()) {
        staff.require(Perm::GiveStaffBadges)?;
    } else {
        staff.require(Perm::GiveBadges)?;
    }
    sqlx::query("DELETE FROM badges WHERE user_id = ? AND badge = ?")
        .bind(uid)
        .bind(&badge)
        .execute(&state.db)
        .await?;
    log(&state, &staff, "badge_remove", Some(uid), None, badge, None).await?;
    Ok(Json(
        json!({ "badges": models::load_badges(&state.db, uid).await? }),
    ))
}

#[derive(Deserialize)]
pub struct RankBody {
    /// A rank, or null to remove staff access.
    rank: Option<String>,
    reason: Option<String>,
}

/// PUT /staff/users/{id}/rank: add staff, change rank, or remove access. Admins manage ranks below
/// Admin; only the Owner can make or remove an Admin. The Owner rank never moves.
pub async fn set_rank(
    State(state): State<AppState>,
    staff: Staff,
    Path(user_id): Path<String>,
    Json(body): Json<RankBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ManageStaff)?;
    let uid = id(&user_id)?;
    let (_, current) = target_rank(&state, uid).await?;
    staff.check_target(uid, current.as_deref(), "change the rank of")?;
    let new = body
        .rank
        .as_deref()
        .map(str::to_lowercase)
        .filter(|r| !r.is_empty());
    if let Some(r) = &new {
        let Some(level) = rank_level(r) else {
            return Err(ApiError::bad("Unknown staff rank."));
        };
        if r == "owner" {
            return Err(ApiError::forbidden(
                "There is exactly one Owner. Use the phoenix CLI on the host to change it.",
            ));
        }
        if staff.rank != "owner" && level >= staff.level {
            return Err(ApiError::forbidden(
                "You can only give ranks below your own.",
            ));
        }
    }
    let reason = need_reason(&body.reason)?;
    sqlx::query("UPDATE users SET staff_rank = ? WHERE id = ?")
        .bind(&new)
        .bind(uid)
        .execute(&state.db)
        .await?;
    // Swap the matching staff-only badge so the profile always shows the current rank.
    let staff_badges = STAFF_BADGES
        .iter()
        .map(|b| format!("'{b}'"))
        .collect::<Vec<_>>()
        .join(",");
    sqlx::query(&format!(
        "DELETE FROM badges WHERE user_id = ? AND badge IN ({staff_badges})"
    ))
    .bind(uid)
    .execute(&state.db)
    .await?;
    if let Some(b) = new.as_deref().and_then(rank_badge) {
        sqlx::query("INSERT INTO badges (user_id, badge, granted_by) VALUES (?, ?, ?)")
            .bind(uid)
            .bind(b)
            .bind(staff.user.id)
            .execute(&state.db)
            .await?;
    }
    // Rank changes take effect on their next request; close live connections so the app reloads.
    state
        .gateway
        .dispatch(Target::Users(vec![uid]), "SESSION_INVALIDATE", json!({}));
    let (action, details) = match (&current, &new) {
        (None, Some(r)) => ("staff_add", format!("Rank set to {r}")),
        (Some(_), None) => (
            "staff_remove",
            "Staff rank and staff badges removed".to_string(),
        ),
        (_, Some(r)) => (
            "staff_rank",
            format!(
                "Rank changed from {} to {r}",
                current.as_deref().unwrap_or("none")
            ),
        ),
        (None, None) => ("staff_remove", "No change".to_string()),
    };
    log(
        &state,
        &staff,
        action,
        Some(uid),
        None,
        details,
        Some(&reason),
    )
    .await?;
    Ok(Json(json!({
        "user": load_user_row(&state, uid).await?,
        "badges": models::load_badges(&state.db, uid).await?,
    })))
}

/// GET /staff/team: every staff account, highest rank first.
pub async fn team(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Vec<UserRow>>> {
    if !can(&staff.rank, Perm::ManageStaff) && !can(&staff.rank, Perm::ViewUsers) {
        staff.require(Perm::ManageStaff)?;
    }
    let mut rows: Vec<UserRow> = sqlx::query_as(&format!(
        "SELECT {USER_ROW_COLS} FROM users WHERE staff_rank IS NOT NULL ORDER BY username"
    ))
    .fetch_all(&state.db)
    .await?;
    for r in &mut rows {
        r.online = state.gateway.is_connected(r.id);
    }
    rows.sort_by_key(|r| {
        std::cmp::Reverse(r.staff_rank.as_deref().and_then(rank_level).unwrap_or(0))
    });
    Ok(Json(rows))
}

// ---------------------------------------------------------------------------------------------
// Servers

#[derive(Serialize, FromRow)]
pub struct ServerRow {
    #[serde(with = "as_string")]
    id: u64,
    name: String,
    icon_url: Option<String>,
    description: Option<String>,
    #[serde(with = "as_string")]
    owner_id: u64,
    owner_username: String,
    member_count: i64,
    community: bool,
    discoverable: bool,
    created_at: DateTime<Utc>,
}

const SERVER_SELECT: &str = "SELECT s.id, s.name, s.icon_url, s.description, s.owner_id, u.username AS owner_username, (SELECT COUNT(*) FROM members m WHERE m.server_id = s.id) AS member_count, s.community, s.discoverable, s.created_at FROM servers s JOIN users u ON u.id = s.owner_id";

#[derive(Deserialize)]
pub struct ServerQuery {
    q: Option<String>,
    /// all, community, discoverable
    filter: Option<String>,
    /// newest, members
    sort: Option<String>,
    limit: Option<u32>,
}

/// GET /staff/servers?q=&filter=&sort=
pub async fn servers(
    State(state): State<AppState>,
    staff: Staff,
    Query(q): Query<ServerQuery>,
) -> ApiResult<Json<Vec<ServerRow>>> {
    staff.require(Perm::ViewServers)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let mut sql = format!("{SERVER_SELECT} WHERE TRUE");
    let term = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if term.is_some() {
        sql.push_str(" AND (s.name LIKE ? OR u.username LIKE ? OR CAST(s.id AS CHAR) = ?)");
    }
    match q.filter.as_deref() {
        Some("community") => sql.push_str(" AND s.community"),
        Some("discoverable") => sql.push_str(" AND s.discoverable"),
        _ => {}
    }
    sql.push_str(match q.sort.as_deref() {
        Some("members") => " ORDER BY member_count DESC, s.id DESC LIMIT ?",
        _ => " ORDER BY s.id DESC LIMIT ?",
    });
    let mut query = sqlx::query_as::<_, ServerRow>(&sql);
    if let Some(t) = term {
        let like = format!(
            "%{}%",
            t.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        query = query.bind(like.clone()).bind(like).bind(t.to_string());
    }
    Ok(Json(query.bind(limit).fetch_all(&state.db).await?))
}

async fn load_server_row(state: &AppState, sid: u64) -> ApiResult<ServerRow> {
    sqlx::query_as(&format!("{SERVER_SELECT} WHERE s.id = ?"))
        .bind(sid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Server"))
}

/// GET /staff/servers/{id}
pub async fn server(
    State(state): State<AppState>,
    staff: Staff,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewServers)?;
    let sid = id(&server_id)?;
    let row = load_server_row(&state, sid).await?;
    let (channels,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM channels WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    let (roles,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM roles WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    let (messages_7d,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM messages m JOIN channels c ON c.id = m.channel_id WHERE c.server_id = ? AND m.created_at >= UTC_TIMESTAMP() - INTERVAL 7 DAY",
    )
    .bind(sid)
    .fetch_one(&state.db)
    .await?;
    let (reports,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM reports r LEFT JOIN messages m ON r.target_type = 'message' AND m.id = r.target_id LEFT JOIN channels c ON c.id = m.channel_id WHERE (r.target_type = 'server' AND r.target_id = ?) OR c.server_id = ?",
    )
    .bind(sid)
    .bind(sid)
    .fetch_one(&state.db)
    .await?;
    let online = {
        let ids: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM members WHERE server_id = ?")
            .bind(sid)
            .fetch_all(&state.db)
            .await?;
        ids.iter()
            .filter(|(u,)| state.gateway.is_connected(*u))
            .count()
    };
    let history: Vec<AuditRow> = sqlx::query_as(&format!(
        "{AUDIT_SELECT} WHERE l.target_server_id = ? AND {} ORDER BY l.id DESC LIMIT 50",
        staff.audit_visibility()
    ))
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(json!({
        "server": row,
        "channels": channels,
        "roles": roles,
        "messages_7d": messages_7d,
        "reports": reports,
        "online": online,
        "history": history,
    })))
}

#[derive(Deserialize)]
pub struct ServerPatch {
    discoverable: Option<bool>,
    reason: Option<String>,
}

/// PATCH /staff/servers/{id}: take a server out of (or back into) Discovery.
pub async fn update_server(
    State(state): State<AppState>,
    staff: Staff,
    Path(server_id): Path<String>,
    Json(body): Json<ServerPatch>,
) -> ApiResult<Json<ServerRow>> {
    staff.require(Perm::ManageDiscovery)?;
    let sid = id(&server_id)?;
    let row = load_server_row(&state, sid).await?;
    if let Some(d) = body.discoverable {
        if d && !row.community {
            return Err(ApiError::bad(
                "Only Community servers can be listed in Discovery.",
            ));
        }
        sqlx::query("UPDATE servers SET discoverable = ? WHERE id = ?")
            .bind(d)
            .bind(sid)
            .execute(&state.db)
            .await?;
        log(
            &state,
            &staff,
            if d {
                "server_discovery_on"
            } else {
                "server_discovery_off"
            },
            Some(row.owner_id),
            Some(sid),
            format!(
                "{} {} Discovery",
                row.name,
                if d { "listed in" } else { "removed from" }
            ),
            clean(&body.reason).as_deref(),
        )
        .await?;
    }
    Ok(Json(load_server_row(&state, sid).await?))
}

#[derive(Deserialize)]
pub struct ReasonBody {
    reason: Option<String>,
}

/// DELETE /staff/servers/{id}: shut a server down for breaking the rules.
pub async fn delete_server(
    State(state): State<AppState>,
    staff: Staff,
    Path(server_id): Path<String>,
    Json(body): Json<ReasonBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::DeleteServers)?;
    let sid = id(&server_id)?;
    let row = load_server_row(&state, sid).await?;
    let reason = need_reason(&body.reason)?;
    state.gateway.dispatch(
        Target::Server(sid),
        "SERVER_DELETE",
        json!({ "id": sid.to_string() }),
    );
    sqlx::query("DELETE FROM servers WHERE id = ?")
        .bind(sid)
        .execute(&state.db)
        .await?;
    log(
        &state,
        &staff,
        "server_delete",
        Some(row.owner_id),
        Some(sid),
        format!("Deleted {} ({} members)", row.name, row.member_count),
        Some(&reason),
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------------------------------------
// Reports and content

#[derive(Serialize, FromRow)]
pub struct ReportRow {
    #[serde(with = "as_string")]
    id: u64,
    #[serde(with = "as_string")]
    reporter_id: u64,
    reporter_username: Option<String>,
    target_type: String,
    #[serde(with = "as_string")]
    target_id: u64,
    reason: String,
    details: Option<String>,
    status: String,
    #[serde(with = "opt_string")]
    assigned_to: Option<u64>,
    assigned_username: Option<String>,
    #[serde(with = "opt_string")]
    resolved_by: Option<u64>,
    resolved_username: Option<String>,
    resolved_at: Option<DateTime<Utc>>,
    resolution_note: Option<String>,
    created_at: DateTime<Utc>,
    #[sqlx(skip)]
    target: Value,
}

const REPORT_SELECT: &str = "SELECT r.id, r.reporter_id, rp.username AS reporter_username, r.target_type, r.target_id, r.reason, r.details, r.status, r.assigned_to, asg.username AS assigned_username, r.resolved_by, rs.username AS resolved_username, r.resolved_at, r.resolution_note, r.created_at FROM reports r LEFT JOIN users rp ON rp.id = r.reporter_id LEFT JOIN users asg ON asg.id = r.assigned_to LEFT JOIN users rs ON rs.id = r.resolved_by";

/// Most serious first.
const SEVERITY: &str = "FIELD(r.reason, 'csam', 'self_harm', 'violence', 'hate', 'harassment', 'impersonation', 'spam', 'other')";

/// What was reported, so staff can judge it without leaving the queue.
async fn report_target(state: &AppState, kind: &str, target: u64) -> ApiResult<Value> {
    Ok(match kind {
        "user" => match target_rank(state, target).await {
            Ok((username, rank)) => {
                json!({ "exists": true, "username": username, "staff_rank": rank })
            }
            Err(_) => json!({ "exists": false }),
        },
        "server" => {
            let row: Option<(String, u64)> =
                sqlx::query_as("SELECT name, owner_id FROM servers WHERE id = ?")
                    .bind(target)
                    .fetch_optional(&state.db)
                    .await?;
            match row {
                Some((name, owner)) => {
                    json!({ "exists": true, "name": name, "owner_id": owner.to_string() })
                }
                None => json!({ "exists": false }),
            }
        }
        "message" => {
            #[allow(clippy::type_complexity)]
            let row: Option<(String, u64, String, u64, Option<String>, Option<u64>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
                "SELECT m.content, m.author_id, u.username, m.channel_id, c.name, c.server_id, s.name, m.created_at FROM messages m JOIN users u ON u.id = m.author_id JOIN channels c ON c.id = m.channel_id LEFT JOIN servers s ON s.id = c.server_id WHERE m.id = ?",
            )
            .bind(target)
            .fetch_optional(&state.db)
            .await?;
            match row {
                Some((
                    content,
                    author,
                    username,
                    channel,
                    channel_name,
                    server,
                    server_name,
                    at,
                )) => {
                    let (files,): (i64,) =
                        sqlx::query_as("SELECT COUNT(*) FROM attachments WHERE message_id = ?")
                            .bind(target)
                            .fetch_one(&state.db)
                            .await?;
                    json!({
                        "exists": true,
                        "content": content.chars().take(2000).collect::<String>(),
                        "author_id": author.to_string(),
                        "author_username": username,
                        "channel_id": channel.to_string(),
                        "channel_name": channel_name,
                        "server_id": server.map(|s| s.to_string()),
                        "server_name": server_name,
                        "attachments": files,
                        "created_at": at,
                    })
                }
                None => json!({ "exists": false }),
            }
        }
        _ => json!({ "exists": false }),
    })
}

#[derive(Deserialize)]
pub struct ReportQuery {
    /// open (default), mine, resolved, dismissed, all
    status: Option<String>,
    limit: Option<u32>,
}

/// GET /staff/reports?status=: the queue, most serious and oldest first.
pub async fn reports(
    State(state): State<AppState>,
    staff: Staff,
    Query(q): Query<ReportQuery>,
) -> ApiResult<Json<Vec<ReportRow>>> {
    staff.require(Perm::ViewReports)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let status = q.status.as_deref().unwrap_or("open");
    let filter = match status {
        "open" => "r.status = 'open'".to_string(),
        "mine" => format!("r.status = 'open' AND r.assigned_to = {}", staff.user.id),
        "resolved" => "r.status = 'resolved'".to_string(),
        "dismissed" => "r.status = 'dismissed'".to_string(),
        _ => "TRUE".to_string(),
    };
    let order = if matches!(status, "open" | "mine") {
        format!("{SEVERITY}, r.id")
    } else {
        "r.id DESC".to_string()
    };
    let mut rows: Vec<ReportRow> = sqlx::query_as(&format!(
        "{REPORT_SELECT} WHERE {filter} ORDER BY {order} LIMIT ?"
    ))
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    for r in &mut rows {
        r.target = report_target(&state, &r.target_type, r.target_id).await?;
    }
    Ok(Json(rows))
}

async fn load_report(state: &AppState, rid: u64) -> ApiResult<ReportRow> {
    let mut r: ReportRow = sqlx::query_as(&format!("{REPORT_SELECT} WHERE r.id = ?"))
        .bind(rid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Report"))?;
    r.target = report_target(state, &r.target_type, r.target_id).await?;
    Ok(r)
}

#[derive(Deserialize)]
pub struct ReportAction {
    /// claim, unclaim, resolve, dismiss, reopen
    action: String,
    note: Option<String>,
}

/// POST /staff/reports/{id}
pub async fn report_action(
    State(state): State<AppState>,
    staff: Staff,
    Path(report_id): Path<String>,
    Json(body): Json<ReportAction>,
) -> ApiResult<Json<ReportRow>> {
    staff.require(Perm::HandleReports)?;
    let rid = id(&report_id)?;
    let report = load_report(&state, rid).await?;
    let note: Option<String> = body
        .note
        .as_deref()
        .map(|n| n.trim().chars().take(1000).collect::<String>())
        .filter(|n| !n.is_empty());
    let target_user = match report.target_type.as_str() {
        "user" => Some(report.target_id),
        "message" => report.target["author_id"]
            .as_str()
            .and_then(|s| s.parse().ok()),
        _ => None,
    };
    let target_server = match report.target_type.as_str() {
        "server" => Some(report.target_id),
        "message" => report.target["server_id"]
            .as_str()
            .and_then(|s| s.parse().ok()),
        _ => None,
    };
    match body.action.as_str() {
        "claim" => {
            sqlx::query("UPDATE reports SET assigned_to = ? WHERE id = ?")
                .bind(staff.user.id)
                .bind(rid)
                .execute(&state.db)
                .await?;
        }
        "unclaim" => {
            sqlx::query("UPDATE reports SET assigned_to = NULL WHERE id = ?")
                .bind(rid)
                .execute(&state.db)
                .await?;
        }
        "resolve" | "dismiss" => {
            let status = if body.action == "resolve" {
                "resolved"
            } else {
                "dismissed"
            };
            sqlx::query("UPDATE reports SET status = ?, resolved_by = ?, resolved_at = CURRENT_TIMESTAMP(3), resolution_note = ?, assigned_to = COALESCE(assigned_to, ?) WHERE id = ?")
                .bind(status)
                .bind(staff.user.id)
                .bind(&note)
                .bind(staff.user.id)
                .bind(rid)
                .execute(&state.db)
                .await?;
            log(
                &state,
                &staff,
                if status == "resolved" {
                    "report_resolve"
                } else {
                    "report_dismiss"
                },
                target_user,
                target_server,
                format!("Report {rid} ({}, {})", report.target_type, report.reason),
                note.as_deref(),
            )
            .await?;
        }
        "reopen" => {
            sqlx::query("UPDATE reports SET status = 'open', resolved_by = NULL, resolved_at = NULL WHERE id = ?")
                .bind(rid)
                .execute(&state.db)
                .await?;
            log(
                &state,
                &staff,
                "report_reopen",
                target_user,
                target_server,
                format!("Report {rid}"),
                note.as_deref(),
            )
            .await?;
        }
        _ => return Err(ApiError::bad("Unknown report action.")),
    }
    Ok(Json(load_report(&state, rid).await?))
}

/// DELETE /staff/messages/{id}: take down a message that breaks the rules.
pub async fn delete_message(
    State(state): State<AppState>,
    staff: Staff,
    Path(message_id): Path<String>,
    Json(body): Json<ReasonBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::RemoveContent)?;
    let mid = id(&message_id)?;
    let reason = need_reason(&body.reason)?;
    let row: Option<(u64, u64, String)> =
        sqlx::query_as("SELECT channel_id, author_id, content FROM messages WHERE id = ?")
            .bind(mid)
            .fetch_optional(&state.db)
            .await?;
    let (cid, author, content) = row.ok_or(ApiError::NotFound("Message"))?;
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    let (_, author_rank) = target_rank(&state, author).await?;
    if author != staff.user.id {
        staff.check_target(author, author_rank.as_deref(), "remove messages from")?;
    }
    let files: Vec<(u64,)> = sqlx::query_as("SELECT id FROM attachments WHERE message_id = ?")
        .bind(mid)
        .fetch_all(&state.db)
        .await?;
    let target = super::channels::target_for(&state, &ch).await?;
    sqlx::query("DELETE FROM messages WHERE id = ?")
        .bind(mid)
        .execute(&state.db)
        .await?;
    super::attachments::delete_files(&state, &files.into_iter().map(|f| f.0).collect::<Vec<_>>())
        .await;
    state.gateway.dispatch(
        target,
        "MESSAGE_DELETE",
        json!({ "id": mid.to_string(), "channel_id": cid.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) }),
    );
    let snippet: String = content.chars().take(200).collect();
    log(
        &state,
        &staff,
        "message_delete",
        Some(author),
        ch.server_id,
        format!("Removed message: {snippet}"),
        Some(&reason),
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------------------------------------
// Audit log and system

#[derive(Deserialize)]
pub struct AuditQuery {
    action: Option<String>,
    actor: Option<String>,
    target: Option<String>,
    before: Option<String>,
    limit: Option<u32>,
}

/// GET /staff/audit: the staff audit log. Nobody can edit or delete entries.
pub async fn audit(
    State(state): State<AppState>,
    staff: Staff,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Json<Vec<AuditRow>>> {
    staff.require(Perm::ViewAudit)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut sql = format!("{AUDIT_SELECT} WHERE {}", staff.audit_visibility());
    let action = q.action.as_deref().filter(|a| !a.is_empty());
    let actor = q
        .actor
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(id)
        .transpose()?;
    let target = q
        .target
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(id)
        .transpose()?;
    let before = q
        .before
        .as_deref()
        .filter(|a| !a.is_empty())
        .map(id)
        .transpose()?;
    if action.is_some() {
        sql.push_str(" AND l.action = ?");
    }
    if actor.is_some() {
        sql.push_str(" AND l.actor_id = ?");
    }
    if target.is_some() {
        sql.push_str(" AND (l.target_user_id = ? OR l.target_server_id = ?)");
    }
    if before.is_some() {
        sql.push_str(" AND l.id < ?");
    }
    sql.push_str(" ORDER BY l.id DESC LIMIT ?");
    let mut query = sqlx::query_as::<_, AuditRow>(&sql);
    if let Some(a) = action {
        query = query.bind(a.to_string());
    }
    if let Some(a) = actor {
        query = query.bind(a);
    }
    if let Some(t) = target {
        query = query.bind(t).bind(t);
    }
    if let Some(b) = before {
        query = query.bind(b);
    }
    Ok(Json(query.bind(limit).fetch_all(&state.db).await?))
}

/// GET /staff/system: health and configuration at a glance.
pub async fn system(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewSystem)?;
    let started = Instant::now();
    let (db_version,): (String,) = sqlx::query_as("SELECT VERSION()")
        .fetch_one(&state.db)
        .await?;
    let db_ms = started.elapsed().as_secs_f64() * 1000.0;
    let (files, bytes): (i64, f64) =
        sqlx::query_as("SELECT COUNT(*), CAST(COALESCE(SUM(size), 0) AS DOUBLE) FROM attachments")
            .fetch_one(&state.db)
            .await?;
    let cfg = &state.cfg;
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": STARTED.elapsed().as_secs(),
        "instance_name": cfg.server.instance_name,
        "public_url": cfg.server.public_url,
        "registration_open": cfg.registration_open(),
        "database": { "version": db_version, "ping_ms": (db_ms * 10.0).round() / 10.0 },
        "gateway": { "online_users": state.gateway.online_count() },
        "cluster": {
            "enabled": state.gateway.clustered(),
            "node_id": state.gateway.node_id(),
            "leader": state.gateway.is_leader(),
            "nodes": state.gateway.cluster_nodes().into_iter()
                .map(|(id, users)| json!({ "id": id, "connected_users": users }))
                .collect::<Vec<_>>(),
            "read_replicas": state.replicas.len(),
            "cdn_url": cfg.cdn.url,
        },
        "storage": {
            "files": files,
            "bytes": bytes,
            "max_upload_mb": cfg.storage.max_upload_mb,
        },
        "features": {
            "voice": cfg.voice.enabled,
            "transcription": cfg.transcription.enabled,
            "live_captions": cfg.transcription.enabled && cfg.transcription.live_captions,
            "embeds": cfg.embeds.enabled,
            "abuse_hash_lists": state.blocked_hashes.len(),
        },
        "limits": { "message_length": cfg.limits.message_length },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_and_admin_have_everything() {
        for p in ALL_PERMS {
            assert!(can("owner", *p));
            assert!(can("admin", *p));
        }
    }

    #[test]
    fn least_privilege() {
        assert!(can("moderator", Perm::ModerateUsers));
        assert!(!can("moderator", Perm::ManageStaff));
        assert!(!can("moderator", Perm::DeleteServers));
        assert!(can("support", Perm::ResetMfa));
        assert!(!can("support", Perm::ModerateUsers));
        assert!(!can("support", Perm::HandleReports));
        assert!(!can("developer", Perm::ViewUsers));
        assert!(can("developer", Perm::ViewSystem));
        assert!(can("community", Perm::GiveBadges));
        assert!(!can("community", Perm::GiveStaffBadges));
        assert!(!can("nobody", Perm::ViewServers));
    }

    #[test]
    fn every_rank_below_owner_has_a_badge() {
        for r in STAFF_RANKS.iter().filter(|r| **r != "owner") {
            let b = rank_badge(r).expect("badge");
            assert!(STAFF_BADGES.contains(&b));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Official account

/// GET /staff/official: the official account and what was sent from it.
pub async fn official(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    staff.require(Perm::SendOfficial)?;
    let mut out = crate::official::summary(&state).await?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(u64, Option<String>, Option<u64>, Option<String>, String, u32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT o.id, s.username, o.recipient_id, r.username, o.content, o.delivered, o.created_at \
         FROM official_messages o LEFT JOIN users s ON s.id = o.sender_id LEFT JOIN users r ON r.id = o.recipient_id \
         ORDER BY o.id DESC LIMIT 50",
    )
    .fetch_all(&state.db)
    .await?;
    out["history"] = rows
        .into_iter()
        .map(|(id, sender, rid, recipient, content, delivered, at)| {
            json!({
                "id": id.to_string(),
                "sender": sender,
                "recipient_id": rid.map(|r| r.to_string()),
                "recipient": recipient,
                "everyone": rid.is_none(),
                "content": content,
                "delivered": delivered,
                "created_at": at,
            })
        })
        .collect();
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct OfficialBody {
    content: String,
    /// A username or user id; leave out (with `everyone: true`) to message every account.
    to: Option<String>,
    #[serde(default)]
    everyone: bool,
}

/// POST /staff/official/messages: send a DM as the official account.
pub async fn send_official(
    State(state): State<AppState>,
    staff: Staff,
    Json(body): Json<OfficialBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::SendOfficial)?;
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(ApiError::bad("Write a message first."));
    }
    let max = state.cfg.limits.message_length.max(4000);
    if content.chars().count() > max {
        return Err(ApiError::bad(format!("Official messages can be up to {max} characters.")));
    }
    let official = crate::official::ensure_account(&state).await?;
    let record = state.id();
    if body.everyone {
        if staff.rank != "owner" && staff.rank != "admin" {
            return Err(ApiError::forbidden("Only the Owner and admins can message everyone."));
        }
        let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE NOT official AND NOT banned")
            .fetch_one(&state.db)
            .await?;
        sqlx::query("INSERT INTO official_messages (id, sender_id, recipient_id, content) VALUES (?, ?, NULL, ?)")
            .bind(record)
            .bind(staff.user.id)
            .bind(&content)
            .execute(&state.db)
            .await?;
        log(&state, &staff, "official_message", None, None, format!("Official message to everyone ({total} accounts)"), Some(&content.chars().take(500).collect::<String>())).await?;
        crate::official::deliver_to_everyone(state.clone(), official, record, content);
        return Ok(Json(json!({ "id": record.to_string(), "everyone": true, "recipients": total })));
    }
    let to = body
        .to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::bad("Pick who to send it to."))?;
    let target: Option<(u64, bool)> = sqlx::query_as(
        "SELECT id, official FROM users WHERE username = ? OR CAST(id AS CHAR) = ?",
    )
    .bind(to.trim_start_matches('@').to_lowercase())
    .bind(to)
    .fetch_optional(&state.db)
    .await?;
    let Some((uid, is_official)) = target else {
        return Err(ApiError::NotFound("User"));
    };
    if is_official {
        return Err(ApiError::bad("That's the official account itself."));
    }
    crate::official::deliver(&state, official, uid, &content).await?;
    sqlx::query("INSERT INTO official_messages (id, sender_id, recipient_id, content, delivered) VALUES (?, ?, ?, ?, 1)")
        .bind(record)
        .bind(staff.user.id)
        .bind(uid)
        .bind(&content)
        .execute(&state.db)
        .await?;
    log(&state, &staff, "official_message", Some(uid), None, "Official message", Some(&content.chars().take(500).collect::<String>())).await?;
    Ok(Json(json!({ "id": record.to_string(), "everyone": false, "recipients": 1 })))
}
