//! Flares: Phoenix's server boosting. Members buy Flares (a monthly subscription each, or one free
//! with Phoenix Plus) and give them to servers. A server's Flare count sets its Flare Level, and
//! each level unlocks perks for everyone there. When payments are off, every server gets every
//! perk, so a self-hosted instance that doesn't charge loses nothing.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::payments::{self, Purchase};
use crate::perms;
use crate::routes::id;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A Flare can be moved to another server this long after it was given.
pub const MOVE_COOLDOWN_DAYS: i64 = 7;
/// A server keeps its level this long after dropping below the Flares it needs.
pub const GRACE_DAYS: i64 = 3;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Perks {
    pub level: u8,
    /// Flares needed for this level.
    pub flares: u32,
    pub emoji: i64,
    pub stickers: i64,
    pub sounds: i64,
    pub audio_kbps: u32,
    pub stream_height: u32,
    pub stream_fps: u32,
    pub upload_mb: u64,
    pub animated_icon: bool,
    pub invite_splash: bool,
    pub banner: bool,
    pub animated_banner: bool,
    pub role_icons: bool,
    pub vanity_url: bool,
}

/// The Flare Level table from the README.
pub const LEVELS: [Perks; 4] = [
    Perks { level: 0, flares: 0, emoji: 50, stickers: 5, sounds: 8, audio_kbps: 96, stream_height: 720, stream_fps: 30, upload_mb: 25, animated_icon: false, invite_splash: false, banner: false, animated_banner: false, role_icons: false, vanity_url: false },
    Perks { level: 1, flares: 2, emoji: 100, stickers: 15, sounds: 24, audio_kbps: 128, stream_height: 720, stream_fps: 60, upload_mb: 25, animated_icon: true, invite_splash: true, banner: false, animated_banner: false, role_icons: false, vanity_url: false },
    Perks { level: 2, flares: 7, emoji: 150, stickers: 30, sounds: 36, audio_kbps: 256, stream_height: 1080, stream_fps: 60, upload_mb: 50, animated_icon: true, invite_splash: true, banner: true, animated_banner: false, role_icons: true, vanity_url: false },
    Perks { level: 3, flares: 14, emoji: 250, stickers: 60, sounds: 48, audio_kbps: 384, stream_height: 1080, stream_fps: 60, upload_mb: 100, animated_icon: true, invite_splash: true, banner: true, animated_banner: true, role_icons: true, vanity_url: true },
];

pub fn level_for(count: u32) -> u8 {
    LEVELS.iter().rev().find(|l| count >= l.flares).map(|l| l.level).unwrap_or(0)
}

/// What a server can use right now.
pub async fn perks_for(state: &AppState, server_id: u64) -> Perks {
    if !payments::enabled(state) {
        return LEVELS[3];
    }
    let level: Option<(u8,)> = sqlx::query_as("SELECT flare_level FROM servers WHERE id = ?")
        .bind(server_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    LEVELS[level.map(|l| l.0 as usize).unwrap_or(0).min(3)]
}

/// Error for a perk the server's level doesn't have yet.
pub fn needs_level(level: u8, what: &str) -> ApiError {
    ApiError::forbidden(format!("{what} unlocks at Flare Level {level}."))
}

// ---------- Slots ----------

pub async fn add_slots(state: &AppState, user_id: u64, source: &str, sub: Option<u64>, n: u32) -> ApiResult<()> {
    for _ in 0..n.min(100) {
        sqlx::query("INSERT INTO flares (id, user_id, source, subscription_id) VALUES (?, ?, ?, ?)")
            .bind(state.id())
            .bind(user_id)
            .bind(source)
            .bind(sub)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

/// Plus comes with one Flare.
pub async fn ensure_plus_slot(state: &AppState, user_id: u64) -> ApiResult<()> {
    let has: Option<(u64,)> = sqlx::query_as("SELECT id FROM flares WHERE user_id = ? AND source = 'plus'")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    if has.is_none() {
        add_slots(state, user_id, "plus", None, 1).await?;
    }
    Ok(())
}

async fn remove_where(state: &AppState, cond: &str, arg: u64) -> ApiResult<()> {
    let rows: Vec<(u64, Option<u64>)> = sqlx::query_as(&format!("SELECT user_id, server_id FROM flares WHERE {cond}"))
        .bind(arg)
        .fetch_all(&state.db)
        .await?;
    sqlx::query(&format!("DELETE FROM flares WHERE {cond}"))
        .bind(arg)
        .execute(&state.db)
        .await?;
    let mut users: Vec<u64> = rows.iter().map(|r| r.0).collect();
    users.dedup();
    for (_, sid) in rows {
        if let Some(sid) = sid {
            recount(state, sid).await?;
        }
    }
    for u in users {
        update_badge(state, u).await?;
    }
    Ok(())
}

pub async fn remove_plus_slot(state: &AppState, user_id: u64) -> ApiResult<()> {
    let rows: Vec<(u64,)> = sqlx::query_as("SELECT id FROM flares WHERE user_id = ? AND source = 'plus'")
        .bind(user_id)
        .fetch_all(&state.db)
        .await?;
    for (fid,) in rows {
        remove_where(state, "id = ?", fid).await?;
    }
    Ok(())
}

pub async fn remove_subscription_slots(state: &AppState, sub_id: u64) -> ApiResult<()> {
    remove_where(state, "subscription_id = ?", sub_id).await
}

// ---------- Levels ----------

/// Count a server's Flares again and move its level (up right away, down after the grace period).
pub async fn recount(state: &AppState, server_id: u64) -> ApiResult<()> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flares WHERE server_id = ?")
        .bind(server_id)
        .fetch_one(&state.db)
        .await?;
    let Some((level, drops_at)): Option<(u8, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT flare_level, flare_level_drops_at FROM servers WHERE id = ?")
            .bind(server_id)
            .fetch_optional(&state.db)
            .await?
    else {
        return Ok(());
    };
    let target = level_for(count as u32);
    let (new_level, new_drop) = if target >= level {
        (target, None)
    } else {
        match drops_at {
            Some(t) if t <= Utc::now() => (target, None),
            Some(t) => (level, Some(t)),
            None => (level, Some(Utc::now() + Duration::days(GRACE_DAYS))),
        }
    };
    sqlx::query("UPDATE servers SET flare_count = ?, flare_level = ?, flare_level_drops_at = ? WHERE id = ?")
        .bind(count)
        .bind(new_level)
        .bind(new_drop)
        .bind(server_id)
        .execute(&state.db)
        .await?;
    if let Some(s) = models::load_server(&state.db, server_id).await? {
        state.gateway.dispatch(Target::Server(server_id), "SERVER_UPDATE", &s);
    }
    Ok(())
}

/// Months on the growing Flare badge.
pub fn badge_tier(since: DateTime<Utc>, now: DateTime<Utc>) -> &'static str {
    let days = (now - since).num_days();
    match days {
        d if d >= 730 => "24",
        d if d >= 365 => "12",
        d if d >= 182 => "6",
        d if d >= 91 => "3",
        d if d >= 30 => "1",
        _ => "0",
    }
}

/// Keep someone's Flare badge in step with whether they're giving Flares, and for how long.
pub async fn update_badge(state: &AppState, user_id: u64) -> ApiResult<()> {
    let (applied,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flares WHERE user_id = ? AND server_id IS NOT NULL")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    if applied == 0 {
        sqlx::query("UPDATE users SET flaring_since = NULL WHERE id = ?")
            .bind(user_id)
            .execute(&state.db)
            .await?;
        let r = sqlx::query("DELETE FROM badges WHERE user_id = ? AND badge = 'flare'")
            .bind(user_id)
            .execute(&state.db)
            .await?;
        if r.rows_affected() > 0 {
            payments::user_changed(state, user_id).await?;
        }
        return Ok(());
    }
    sqlx::query("UPDATE users SET flaring_since = COALESCE(flaring_since, CURRENT_TIMESTAMP(3)) WHERE id = ?")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    let (since,): (DateTime<Utc>,) = sqlx::query_as("SELECT flaring_since FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    payments::grant_badge(state, user_id, "flare", Some(badge_tier(since, Utc::now()))).await
}

/// Drop levels whose grace period is over, and grow Flare badges.
pub async fn sweep(state: &AppState) -> ApiResult<()> {
    let due: Vec<(u64,)> = sqlx::query_as(
        "SELECT id FROM servers WHERE flare_level_drops_at IS NOT NULL AND flare_level_drops_at <= CURRENT_TIMESTAMP(3)",
    )
    .fetch_all(&state.db)
    .await?;
    for (sid,) in due {
        recount(state, sid).await?;
    }
    let flaring: Vec<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE flaring_since IS NOT NULL")
        .fetch_all(&state.db)
        .await?;
    for (uid,) in flaring {
        update_badge(state, uid).await?;
    }
    Ok(())
}

// ---------- API ----------

#[derive(Serialize, sqlx::FromRow)]
struct FlareRow {
    #[serde(with = "crate::ids::as_string")]
    id: u64,
    source: String,
    #[serde(with = "crate::ids::opt_string")]
    server_id: Option<u64>,
    applied_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    movable_at: Option<DateTime<Utc>>,
    #[serde(with = "crate::ids::opt_string")]
    subscription_id: Option<u64>,
}

fn flare_price(state: &AppState, plus: bool) -> u32 {
    let p = &state.cfg.payments;
    if plus {
        p.flare_monthly_cents * (100 - p.plus_flare_discount_percent.min(100)) / 100
    } else {
        p.flare_monthly_cents
    }
}

/// GET /users/@me/flares
pub async fn mine(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let mut rows: Vec<FlareRow> = sqlx::query_as(
        "SELECT id, source, server_id, applied_at, subscription_id FROM flares WHERE user_id = ? ORDER BY created_at",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    for r in &mut rows {
        r.movable_at = r.applied_at.map(|t| t + Duration::days(MOVE_COOLDOWN_DAYS));
    }
    let plus = payments::has_plus(&state, user.id).await?;
    Ok(Json(json!({
        "flares": rows,
        "price_cents": flare_price(&state, plus),
        "full_price_cents": state.cfg.payments.flare_monthly_cents,
        "currency": state.cfg.payments.currency,
        "levels": LEVELS,
    })))
}

#[derive(Deserialize)]
pub struct BuyBody {
    quantity: u32,
}

/// POST /users/@me/flares — buy Flares (monthly).
pub async fn buy(State(state): State<AppState>, user: AuthUser, Json(b): Json<BuyBody>) -> ApiResult<Json<payments::Checkout>> {
    if !(1..=30).contains(&b.quantity) {
        return Err(ApiError::bad("You can buy 1 to 30 Flares at a time."));
    }
    let plus = payments::has_plus(&state, user.id).await?;
    let p = Purchase {
        kind: "flares".into(),
        ref_id: None,
        quantity: b.quantity,
        unit_cents: flare_price(&state, plus),
        interval: Some("month"),
        title: if b.quantity == 1 { "Flare".into() } else { format!("{} Flares", b.quantity) },
        metadata: json!({}),
    };
    Ok(Json(payments::checkout(&state, user.id, p).await?))
}

#[derive(Deserialize)]
pub struct ApplyBody {
    /// The server to give it to, or null to take it back.
    #[serde(default, with = "crate::ids::opt_string")]
    server_id: Option<u64>,
}

/// PUT /users/@me/flares/{flare_id} — give a Flare to a server, move it, or take it back.
pub async fn apply(
    State(state): State<AppState>,
    user: AuthUser,
    Path(flare_id): Path<String>,
    Json(b): Json<ApplyBody>,
) -> ApiResult<Json<Value>> {
    payments::require_enabled(&state)?;
    let fid = id(&flare_id)?;
    let row: Option<(Option<u64>, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT server_id, applied_at FROM flares WHERE id = ? AND user_id = ?")
            .bind(fid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let (current, applied_at) = row.ok_or(ApiError::NotFound("Flare"))?;
    if current == b.server_id {
        return Ok(Json(json!({ "ok": true })));
    }
    if let (Some(_), Some(at)) = (current, applied_at) {
        let free_at = at + Duration::days(MOVE_COOLDOWN_DAYS);
        if free_at > Utc::now() {
            return Err(ApiError::bad(format!(
                "You can move this Flare on {}.",
                free_at.format("%B %-d")
            )));
        }
    }
    if let Some(sid) = b.server_id {
        perms::server_perms(&state.db, sid, user.id)
            .await?
            .ok_or_else(|| ApiError::bad("You can only give Flares to servers you're in."))?;
    }
    sqlx::query("UPDATE flares SET server_id = ?, applied_at = IF(? IS NULL, NULL, CURRENT_TIMESTAMP(3)) WHERE id = ?")
        .bind(b.server_id)
        .bind(b.server_id)
        .bind(fid)
        .execute(&state.db)
        .await?;
    for sid in [current, b.server_id].into_iter().flatten() {
        recount(&state, sid).await?;
    }
    update_badge(&state, user.id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /servers/{server_id}/flares — the server's level, perks, and who's giving Flares.
pub async fn server(State(state): State<AppState>, user: AuthUser, Path(server_id): Path<String>) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    perms::server_perms(&state.db, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    let (count, level, drops_at): (u32, u8, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT flare_count, flare_level, flare_level_drops_at FROM servers WHERE id = ?")
            .bind(sid)
            .fetch_one(&state.db)
            .await?;
    let givers: Vec<(u64, i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT user_id, COUNT(*), MIN(applied_at) FROM flares WHERE server_id = ? GROUP BY user_id ORDER BY MIN(applied_at)",
    )
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    let givers: Vec<Value> = givers
        .into_iter()
        .map(|(u, n, since)| json!({ "user_id": u.to_string(), "count": n, "since": since }))
        .collect();
    Ok(Json(json!({
        "enabled": payments::enabled(&state),
        "count": count,
        "level": level,
        "level_drops_at": drops_at,
        "perks": perks_for(&state, sid).await,
        "levels": LEVELS,
        "givers": givers,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!(level_for(0), 0);
        assert_eq!(level_for(1), 0);
        assert_eq!(level_for(2), 1);
        assert_eq!(level_for(6), 1);
        assert_eq!(level_for(7), 2);
        assert_eq!(level_for(14), 3);
        assert_eq!(level_for(500), 3);
    }

    #[test]
    fn badge_tiers() {
        let now = Utc::now();
        assert_eq!(badge_tier(now, now), "0");
        assert_eq!(badge_tier(now - Duration::days(40), now), "1");
        assert_eq!(badge_tier(now - Duration::days(100), now), "3");
        assert_eq!(badge_tier(now - Duration::days(400), now), "12");
        assert_eq!(badge_tier(now - Duration::days(800), now), "24");
    }
}
