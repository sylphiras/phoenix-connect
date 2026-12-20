//! Phase 6 creator tools: server subscriptions (tiers that come with a role), tip jars, content
//! drops (scheduled posts with optional early access for subscribers), and the creator dashboard.
//!
//! Money goes through the payments layer (`crate::payments`, which calls back through `creator_hooks`); Phoenix's 15% cut and the creator's
//! 85% are recorded in the shared seller ledger, and creators cash out through the same payout
//! flow as app developers.

use crate::auth::AuthUser;
use crate::payments::{self, Checkout, Purchase};
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::perms;
use crate::routes::channels::target_for;
use crate::routes::id;
use crate::routes::servers::member_perms;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_TIERS: i64 = 10;
const MIN_PRICE: u32 = 100;
const MAX_PRICE: u32 = 50_000;
const MAX_TIP: u32 = 50_000;
const MAX_SCHEDULED_DROPS: i64 = 50;
/// Each paid month runs this long.
const PERIOD_DAYS: i64 = 30;
/// Extra time before an unrenewed subscription ends (renewals can arrive a little late).
const GRACE_DAYS: i64 = 3;

#[derive(Serialize, sqlx::FromRow)]
pub struct Tier {
    #[serde(with = "crate::ids::as_string")]
    id: u64,
    #[serde(with = "crate::ids::as_string")]
    server_id: u64,
    name: String,
    description: Option<String>,
    price_cents: u32,
    #[serde(with = "crate::ids::opt_string")]
    role_id: Option<u64>,
    position: i32,
    active: bool,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    subscribers: Option<i64>,
}

const TIER_COLS: &str = "id, server_id, name, description, price_cents, role_id, position, active";

#[derive(Serialize, sqlx::FromRow)]
struct Subscription {
    #[serde(with = "crate::ids::as_string")]
    tier_id: u64,
    status: String,
    started_at: DateTime<Utc>,
    current_period_end: Option<DateTime<Utc>>,
}

async fn can_manage(state: &AppState, sid: u64, user_id: u64) -> ApiResult<bool> {
    Ok(member_perms(state, sid, user_id).await? & perms::MANAGE_SERVER != 0)
}

async fn require_manager(state: &AppState, sid: u64, user_id: u64) -> ApiResult<()> {
    if !can_manage(state, sid, user_id).await? {
        return Err(ApiError::forbidden("You need Manage Server to use the creator tools."));
    }
    Ok(())
}

async fn load_tiers(state: &AppState, sid: u64, all: bool) -> ApiResult<Vec<Tier>> {
    let mut tiers: Vec<Tier> = sqlx::query_as(&format!(
        "SELECT {TIER_COLS} FROM creator_tiers WHERE server_id = ? {} ORDER BY position, price_cents",
        if all { "" } else { "AND active" }
    ))
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    if all {
        for t in tiers.iter_mut() {
            let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM creator_subscriptions WHERE tier_id = ? AND status <> 'ended'")
                .bind(t.id)
                .fetch_one(&state.db)
                .await?;
            t.subscribers = Some(n);
        }
    }
    Ok(tiers)
}

async fn load_tier(state: &AppState, sid: u64, tid: u64) -> ApiResult<Tier> {
    sqlx::query_as(&format!("SELECT {TIER_COLS} FROM creator_tiers WHERE id = ? AND server_id = ?"))
        .bind(tid)
        .bind(sid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Tier"))
}

async fn settings(state: &AppState, sid: u64) -> ApiResult<(bool, u32, Option<String>)> {
    let s: Option<(bool, u32, Option<String>)> =
        sqlx::query_as("SELECT tips_enabled, tip_min_cents, about FROM creator_settings WHERE server_id = ?")
            .bind(sid)
            .fetch_optional(&state.db)
            .await?;
    Ok(s.unwrap_or((false, 100, None)))
}

/// What the server's support page shows: GET /servers/{id}/creator
pub async fn overview(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let manager = can_manage(&state, sid, user.id).await?;
    let (tips_enabled, tip_min_cents, about) = settings(&state, sid).await?;
    let mine: Option<Subscription> = sqlx::query_as(
        "SELECT tier_id, status, started_at, current_period_end FROM creator_subscriptions WHERE server_id = ? AND user_id = ? AND status <> 'ended'",
    )
    .bind(sid)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(json!({
        "tips_enabled": tips_enabled,
        "tip_min_cents": tip_min_cents,
        "about": about,
        "tiers": load_tiers(&state, sid, manager).await?,
        "subscription": mine,
        "can_manage": manager,
        "platform_cut_percent": 15,
    })))
}

/// Whether a server has anything to support, for the sidebar button (in the server payload).
pub async fn has_support(state: &AppState, sid: u64) -> ApiResult<bool> {
    let r: Option<(u64,)> = sqlx::query_as(
        "SELECT server_id FROM creator_settings WHERE server_id = ? AND tips_enabled \
         UNION SELECT server_id FROM creator_tiers WHERE server_id = ? AND active LIMIT 1",
    )
    .bind(sid)
    .bind(sid)
    .fetch_optional(&state.db)
    .await?;
    Ok(r.is_some())
}

#[derive(Deserialize)]
pub struct SettingsBody {
    tips_enabled: Option<bool>,
    tip_min_cents: Option<u32>,
    about: Option<String>,
}

/// PATCH /servers/{id}/creator
pub async fn update_settings(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<SettingsBody>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let (tips, min, about) = settings(&state, sid).await?;
    let min = body.tip_min_cents.unwrap_or(min);
    if !(MIN_PRICE..=MAX_TIP).contains(&min) {
        return Err(ApiError::bad("The smallest tip has to be between $1 and $500."));
    }
    let about = match body.about {
        Some(a) => Some(a.chars().take(1000).collect::<String>()).filter(|a| !a.trim().is_empty()),
        None => about,
    };
    sqlx::query(
        "INSERT INTO creator_settings (server_id, tips_enabled, tip_min_cents, about) VALUES (?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE tips_enabled = VALUES(tips_enabled), tip_min_cents = VALUES(tip_min_cents), about = VALUES(about)",
    )
    .bind(sid)
    .bind(body.tips_enabled.unwrap_or(tips))
    .bind(min)
    .bind(about)
    .execute(&state.db)
    .await?;
    announce(&state, sid).await;
    overview(State(state), user, Path(server_id)).await
}

/// Let members' apps know the support page changed (so the sidebar button appears or goes).
async fn announce(state: &AppState, sid: u64) {
    if let Ok(has) = has_support(state, sid).await {
        state.gateway.dispatch(
            Target::Server(sid),
            "SERVER_UPDATE",
            json!({ "id": sid.to_string(), "creator_support": has }),
        );
    }
}

#[derive(Deserialize)]
pub struct TierBody {
    name: Option<String>,
    description: Option<String>,
    price_cents: Option<u32>,
    role_id: Option<Option<String>>,
    /// Make a new role named after the tier and use it.
    #[serde(default)]
    create_role: bool,
    position: Option<i32>,
    active: Option<bool>,
}

fn check_price(p: u32) -> ApiResult<()> {
    if !(MIN_PRICE..=MAX_PRICE).contains(&p) {
        return Err(ApiError::bad("Tiers cost between $1 and $500 a month."));
    }
    Ok(())
}

async fn tier_role(state: &AppState, sid: u64, user: &AuthUser, name: &str, body: &TierBody) -> ApiResult<Option<Option<u64>>> {
    if body.create_role {
        let p = member_perms(state, sid, user.id).await?;
        perms::require(p, perms::MANAGE_ROLES, "make roles")?;
        let rid = state.id();
        sqlx::query("INSERT INTO roles (id, server_id, name, color, position, permissions, hoist, mentionable) VALUES (?, ?, ?, ?, 1, 0, TRUE, FALSE)")
            .bind(rid)
            .bind(sid)
            .bind(name)
            .bind(0xFF7A1Au32)
            .execute(&state.db)
            .await?;
        if let Some(role) = models::load_roles(&state.db, sid).await?.into_iter().find(|r| r.id == rid) {
            state.gateway.dispatch(Target::Server(sid), "ROLE_CREATE", &role);
        }
        return Ok(Some(Some(rid)));
    }
    match &body.role_id {
        Some(Some(r)) => {
            let rid = id(r)?;
            if rid == sid || !models::load_roles(&state.db, sid).await?.iter().any(|x| x.id == rid) {
                return Err(ApiError::bad("Pick one of this server's roles."));
            }
            perms::require(member_perms(state, sid, user.id).await?, perms::MANAGE_ROLES, "hand out roles")?;
            Ok(Some(Some(rid)))
        }
        Some(None) => Ok(Some(None)),
        None => Ok(None),
    }
}

/// POST /servers/{id}/creator/tiers
pub async fn create_tier(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<TierBody>,
) -> ApiResult<Json<Tier>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let name: String = body.name.clone().unwrap_or_default().trim().chars().take(64).collect();
    if name.is_empty() {
        return Err(ApiError::bad("Give the tier a name."));
    }
    let price = body.price_cents.unwrap_or(0);
    check_price(price)?;
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM creator_tiers WHERE server_id = ? AND active")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    if n >= MAX_TIERS {
        return Err(ApiError::bad("Servers can have up to 10 tiers."));
    }
    let role = tier_role(&state, sid, &user, &name, &body).await?.flatten();
    let tid = state.id();
    sqlx::query("INSERT INTO creator_tiers (id, server_id, name, description, price_cents, role_id, position) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(tid)
        .bind(sid)
        .bind(&name)
        .bind(body.description.as_ref().map(|d| d.chars().take(1000).collect::<String>()))
        .bind(price)
        .bind(role)
        .bind(body.position.unwrap_or(n as i32))
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, sid, Some(user.id), "creator_tier_create", Some(tid), None, json!({ "name": name, "price_cents": price })).await;
    announce(&state, sid).await;
    Ok(Json(load_tier(&state, sid, tid).await?))
}

/// PATCH /servers/{id}/creator/tiers/{tier}. Price changes apply to new subscribers.
pub async fn update_tier(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, tier_id)): Path<(String, String)>,
    Json(body): Json<TierBody>,
) -> ApiResult<Json<Tier>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let tier = load_tier(&state, sid, id(&tier_id)?).await?;
    if let Some(n) = &body.name {
        let n: String = n.trim().chars().take(64).collect();
        if n.is_empty() {
            return Err(ApiError::bad("Give the tier a name."));
        }
        sqlx::query("UPDATE creator_tiers SET name = ? WHERE id = ?").bind(n).bind(tier.id).execute(&state.db).await?;
    }
    if let Some(d) = &body.description {
        let d: String = d.chars().take(1000).collect();
        sqlx::query("UPDATE creator_tiers SET description = ? WHERE id = ?")
            .bind((!d.trim().is_empty()).then_some(d))
            .bind(tier.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(p) = body.price_cents {
        check_price(p)?;
        sqlx::query("UPDATE creator_tiers SET price_cents = ? WHERE id = ?").bind(p).bind(tier.id).execute(&state.db).await?;
    }
    if let Some(role) = tier_role(&state, sid, &user, &tier.name, &body).await? {
        sqlx::query("UPDATE creator_tiers SET role_id = ? WHERE id = ?").bind(role).bind(tier.id).execute(&state.db).await?;
    }
    if let Some(p) = body.position {
        sqlx::query("UPDATE creator_tiers SET position = ? WHERE id = ?").bind(p).bind(tier.id).execute(&state.db).await?;
    }
    if let Some(a) = body.active {
        sqlx::query("UPDATE creator_tiers SET active = ? WHERE id = ?").bind(a).bind(tier.id).execute(&state.db).await?;
    }
    announce(&state, sid).await;
    Ok(Json(load_tier(&state, sid, tier.id).await?))
}

/// DELETE /servers/{id}/creator/tiers/{tier}: retire it. Current subscribers keep it until they cancel.
pub async fn retire_tier(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, tier_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let tier = load_tier(&state, sid, id(&tier_id)?).await?;
    let (subs,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM creator_subscriptions WHERE tier_id = ? AND status <> 'ended'")
        .bind(tier.id)
        .fetch_one(&state.db)
        .await?;
    if subs == 0 {
        sqlx::query("DELETE FROM creator_tiers WHERE id = ?").bind(tier.id).execute(&state.db).await?;
    } else {
        sqlx::query("UPDATE creator_tiers SET active = FALSE WHERE id = ?").bind(tier.id).execute(&state.db).await?;
    }
    crate::audit::log(&state, sid, Some(user.id), "creator_tier_delete", Some(tier.id), None, json!({ "name": tier.name })).await;
    announce(&state, sid).await;
    Ok(Json(json!({ "ok": true, "retired": subs > 0 })))
}

/// POST /servers/{id}/creator/tiers/{tier}/subscribe
pub async fn subscribe(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, tier_id)): Path<(String, String)>,
) -> ApiResult<Json<Checkout>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    let tier = load_tier(&state, sid, id(&tier_id)?).await?;
    if !tier.active {
        return Err(ApiError::bad("This tier isn't open to new subscribers."));
    }
    let current: Option<(u64, String)> =
        sqlx::query_as("SELECT tier_id, status FROM creator_subscriptions WHERE server_id = ? AND user_id = ? AND status = 'active'")
            .bind(sid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    if current.is_some() {
        return Err(ApiError::bad("You already subscribe here. Cancel first to switch tiers."));
    }
    let server = models::load_server(&state.db, sid).await?.ok_or(ApiError::NotFound("Server"))?;
    let co = payments::checkout(
        &state,
        user.id,
        Purchase {
            kind: "creator_tier".into(),
            ref_id: Some(tier.id),
            quantity: 1,
            unit_cents: tier.price_cents,
            interval: Some("month"),
            title: format!("{} · {}", server.name, tier.name),
            metadata: json!({ "server_id": sid.to_string() }),
        },
    )
    .await?;
    Ok(Json(co))
}

/// DELETE /servers/{id}/creator/subscription: cancel. Perks last until the paid month ends.
pub async fn cancel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let sub: Option<(u64,)> =
        sqlx::query_as("SELECT tier_id FROM creator_subscriptions WHERE server_id = ? AND user_id = ? AND status = 'active'")
            .bind(sid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((tier_id,)) = sub else {
        return Err(ApiError::NotFound("Subscription"));
    };
    // Stop the recurring charge; perks last until the paid period ends.
    let billing: Option<(u64,)> = sqlx::query_as(
        "SELECT id FROM billing_subscriptions WHERE user_id = ? AND kind = 'creator_tier' AND ref_id = ? AND status = 'active' ORDER BY id DESC LIMIT 1",
    )
    .bind(user.id)
    .bind(tier_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some((bid,)) = billing {
        if let Some(b) = payments::load_subscription(&state, bid).await? {
            payments::set_cancel(&state, &b, true).await?;
        }
    }
    sqlx::query("UPDATE creator_subscriptions SET status = 'canceled' WHERE server_id = ? AND user_id = ?")
        .bind(sid)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct TipBody {
    amount_cents: u32,
    message: Option<String>,
}

/// POST /servers/{id}/creator/tips
pub async fn tip(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<TipBody>,
) -> ApiResult<Json<Checkout>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    let (enabled, min, _) = settings(&state, sid).await?;
    if !enabled {
        return Err(ApiError::bad("This server's tip jar is closed."));
    }
    if body.amount_cents < min || body.amount_cents > MAX_TIP {
        return Err(ApiError::bad(format!("Tips here are between ${:.2} and $500.", min as f64 / 100.0)));
    }
    let message: Option<String> = body
        .message
        .map(|m| m.trim().chars().filter(|c| !c.is_control()).take(300).collect())
        .filter(|m: &String| !m.is_empty());
    let tid = state.id();
    sqlx::query("INSERT INTO creator_tips (id, server_id, user_id, amount_cents, message) VALUES (?, ?, ?, ?, ?)")
        .bind(tid)
        .bind(sid)
        .bind(user.id)
        .bind(body.amount_cents)
        .bind(&message)
        .execute(&state.db)
        .await?;
    let server = models::load_server(&state.db, sid).await?.ok_or(ApiError::NotFound("Server"))?;
    let co = payments::checkout(
        &state,
        user.id,
        Purchase {
            kind: "creator_tip".into(),
            ref_id: Some(tid),
            quantity: 1,
            unit_cents: body.amount_cents,
            interval: None,
            title: format!("Tip for {}", server.name),
            metadata: json!({ "server_id": sid.to_string() }),
        },
    )
    .await;
    if co.is_err() {
        sqlx::query("DELETE FROM creator_tips WHERE id = ?").bind(tid).execute(&state.db).await?;
    }
    Ok(Json(co?))
}

// ---------- Payment callbacks (called by the payments layer) ----------

async fn set_role(state: &AppState, sid: u64, user_id: u64, role: Option<u64>, add: bool) -> ApiResult<()> {
    let Some(rid) = role else { return Ok(()) };
    if models::load_member(&state.db, sid, user_id).await?.is_none() {
        return Ok(());
    }
    let q = if add {
        "INSERT IGNORE INTO member_roles (server_id, user_id, role_id) VALUES (?, ?, ?)"
    } else {
        "DELETE FROM member_roles WHERE server_id = ? AND user_id = ? AND role_id = ?"
    };
    sqlx::query(q).bind(sid).bind(user_id).bind(rid).execute(&state.db).await?;
    if let Some(m) = models::load_member(&state.db, sid, user_id).await? {
        state.gateway.dispatch(Target::Server(sid), "MEMBER_UPDATE", &m);
    }
    crate::routes::moderation::resync(state, sid, user_id).await;
    Ok(())
}

/// Money for a creator purchase (or a monthly renewal) arrived.
pub async fn on_paid(
    state: &AppState,
    payment_id: u64,
    buyer_id: u64,
    kind: &str,
    ref_id: Option<u64>,
    gross_cents: u32,
) -> ApiResult<()> {
    let Some(rid) = ref_id else { return Ok(()) };
    match kind {
        "creator_tier" => {
            let t: Option<(u64, String, Option<u64>)> = sqlx::query_as("SELECT server_id, name, role_id FROM creator_tiers WHERE id = ?")
                .bind(rid)
                .fetch_optional(&state.db)
                .await?;
            let Some((sid, name, role)) = t else { return Ok(()) };
            let until = Utc::now() + Duration::days(PERIOD_DAYS);
            // A renewal pushes the end date out; a new subscription (or a switch of tier) starts fresh.
            sqlx::query(
                "INSERT INTO creator_subscriptions (id, server_id, tier_id, user_id, status, current_period_end) VALUES (?, ?, ?, ?, 'active', ?) \
                 ON DUPLICATE KEY UPDATE started_at = IF(status = 'ended' OR tier_id <> VALUES(tier_id), CURRENT_TIMESTAMP(3), started_at), \
                 tier_id = VALUES(tier_id), status = 'active', current_period_end = VALUES(current_period_end), ended_at = NULL",
            )
            .bind(state.id())
            .bind(sid)
            .bind(rid)
            .bind(buyer_id)
            .bind(until)
            .execute(&state.db)
            .await?;
            set_role(state, sid, buyer_id, role, true).await?;
            let owner = crate::routes::servers::owner_of(state, sid).await?;
            crate::marketplace::record_sale(state, payment_id, owner, Some(sid), None, &format!("Subscription: {name}"), gross_cents).await?;
            state.gateway.dispatch(
                Target::Users(vec![buyer_id, owner]),
                "CREATOR_SUBSCRIPTION_UPDATE",
                json!({ "server_id": sid.to_string(), "user_id": buyer_id.to_string(), "tier_id": rid.to_string(), "status": "active" }),
            );
        }
        "creator_tip" => {
            let t: Option<(u64, u32)> = sqlx::query_as("SELECT server_id, amount_cents FROM creator_tips WHERE id = ?")
                .bind(rid)
                .fetch_optional(&state.db)
                .await?;
            let Some((sid, _)) = t else { return Ok(()) };
            sqlx::query("UPDATE creator_tips SET paid = TRUE, payment_id = ? WHERE id = ?")
                .bind(payment_id)
                .bind(rid)
                .execute(&state.db)
                .await?;
            let owner = crate::routes::servers::owner_of(state, sid).await?;
            crate::marketplace::record_sale(state, payment_id, owner, Some(sid), None, "Tip", gross_cents).await?;
            state.gateway.dispatch(
                Target::Users(vec![owner]),
                "CREATOR_TIP",
                json!({ "server_id": sid.to_string(), "user_id": buyer_id.to_string(), "amount_cents": gross_cents }),
            );
        }
        _ => {}
    }
    Ok(())
}

/// A subscription stopped (canceled and run out, or payment failed). Called by the payments layer.
pub async fn on_subscription_ended(state: &AppState, buyer_id: u64, kind: &str, ref_id: Option<u64>) -> ApiResult<()> {
    if kind != "creator_tier" {
        return Ok(());
    }
    let Some(tier_id) = ref_id else { return Ok(()) };
    let t: Option<(u64, Option<u64>)> = sqlx::query_as("SELECT server_id, role_id FROM creator_tiers WHERE id = ?")
        .bind(tier_id)
        .fetch_optional(&state.db)
        .await?;
    let Some((sid, role)) = t else { return Ok(()) };
    end_subscription(state, sid, buyer_id, role).await
}

/// A creator purchase was refunded: a subscription ends now, a tip no longer counts.
pub async fn on_refund(state: &AppState, buyer_id: u64, kind: &str, ref_id: Option<u64>) -> ApiResult<()> {
    match kind {
        "creator_tier" => on_subscription_ended(state, buyer_id, kind, ref_id).await,
        "creator_tip" => {
            if let Some(tid) = ref_id {
                sqlx::query("UPDATE creator_tips SET paid = FALSE WHERE id = ?").bind(tid).execute(&state.db).await?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

async fn end_subscription(state: &AppState, sid: u64, user_id: u64, role: Option<u64>) -> ApiResult<()> {
    sqlx::query("UPDATE creator_subscriptions SET status = 'ended', ended_at = CURRENT_TIMESTAMP(3) WHERE server_id = ? AND user_id = ?")
        .bind(sid)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    set_role(state, sid, user_id, role, false).await?;
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "CREATOR_SUBSCRIPTION_UPDATE",
        json!({ "server_id": sid.to_string(), "user_id": user_id.to_string(), "status": "ended" }),
    );
    Ok(())
}

// ---------- Content drops ----------

#[derive(Serialize, sqlx::FromRow)]
pub struct Drop {
    #[serde(with = "crate::ids::as_string")]
    id: u64,
    #[serde(with = "crate::ids::as_string")]
    server_id: u64,
    #[serde(with = "crate::ids::as_string")]
    author_id: u64,
    title: String,
    content: String,
    #[serde(with = "crate::ids::as_string")]
    channel_id: u64,
    publish_at: DateTime<Utc>,
    #[serde(with = "crate::ids::opt_string")]
    early_channel_id: Option<u64>,
    early_hours: u32,
    status: u8,
    #[serde(with = "crate::ids::opt_string")]
    message_id: Option<u64>,
    created_at: DateTime<Utc>,
}

const DROP_COLS: &str = "id, server_id, author_id, title, content, channel_id, publish_at, early_channel_id, early_hours, status, message_id, created_at";

/// GET /servers/{id}/creator/drops
pub async fn drops(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Drop>>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    Ok(Json(
        sqlx::query_as(&format!("SELECT {DROP_COLS} FROM content_drops WHERE server_id = ? ORDER BY status, publish_at DESC LIMIT 100"))
            .bind(sid)
            .fetch_all(&state.db)
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct DropBody {
    title: String,
    content: String,
    channel_id: String,
    publish_at: DateTime<Utc>,
    early_channel_id: Option<String>,
    #[serde(default)]
    early_hours: u32,
}

async fn check_channel(state: &AppState, sid: u64, cid: u64, user_id: u64) -> ApiResult<()> {
    let ch = models::load_channel(&state.db, cid).await?.ok_or(ApiError::NotFound("Channel"))?;
    if ch.server_id != Some(sid) || !matches!(ch.kind, 0 | 5) {
        return Err(ApiError::bad("Pick a text or announcement channel in this server."));
    }
    let p = perms::channel_perms(&state.db, cid, user_id).await?;
    perms::require(p, perms::VIEW_CHANNEL | perms::SEND_MESSAGES, "post in that channel")?;
    Ok(())
}

/// POST /servers/{id}/creator/drops: schedule a post.
pub async fn create_drop(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<DropBody>,
) -> ApiResult<Json<Drop>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let title: String = body.title.trim().chars().take(200).collect();
    let content = body.content.trim().to_owned();
    if title.is_empty() || content.is_empty() {
        return Err(ApiError::bad("A drop needs a title and something to say."));
    }
    if content.chars().count() > state.cfg.limits.message_length {
        return Err(ApiError::bad(format!("Drops can be up to {} characters.", state.cfg.limits.message_length)));
    }
    if body.publish_at > Utc::now() + Duration::days(365) {
        return Err(ApiError::bad("Schedule drops up to a year ahead."));
    }
    let cid = id(&body.channel_id)?;
    check_channel(&state, sid, cid, user.id).await?;
    let early = body.early_channel_id.as_deref().filter(|s| !s.is_empty()).map(id).transpose()?;
    if let Some(e) = early {
        check_channel(&state, sid, e, user.id).await?;
        if e == cid {
            return Err(ApiError::bad("Early access goes to a different channel, like one only subscribers can see."));
        }
        if !(1..=24 * 14).contains(&body.early_hours) {
            return Err(ApiError::bad("Early access can start 1 hour to 2 weeks before."));
        }
    }
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM content_drops WHERE server_id = ? AND status < 2")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    if n >= MAX_SCHEDULED_DROPS {
        return Err(ApiError::bad("You have a lot of drops waiting already."));
    }
    let did = state.id();
    sqlx::query("INSERT INTO content_drops (id, server_id, author_id, title, content, channel_id, publish_at, early_channel_id, early_hours) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(did)
        .bind(sid)
        .bind(user.id)
        .bind(&title)
        .bind(&content)
        .bind(cid)
        .bind(body.publish_at)
        .bind(early)
        .bind(if early.is_some() { body.early_hours } else { 0 })
        .execute(&state.db)
        .await?;
    crate::audit::log(&state, sid, Some(user.id), "content_drop_create", Some(did), None, json!({ "title": title })).await;
    // Anything already due goes out right away.
    run_drops(&state).await?;
    Ok(Json(
        sqlx::query_as(&format!("SELECT {DROP_COLS} FROM content_drops WHERE id = ?"))
            .bind(did)
            .fetch_one(&state.db)
            .await?,
    ))
}

/// DELETE /servers/{id}/creator/drops/{drop}: cancel a drop that hasn't gone out to everyone yet.
pub async fn delete_drop(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, drop_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let n = sqlx::query("DELETE FROM content_drops WHERE id = ? AND server_id = ? AND status < 2")
        .bind(id(&drop_id)?)
        .bind(sid)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::bad("That drop already went out (delete the message instead)."));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Post a message as `author` from a background job, the same way the API would.
async fn post_as(state: &AppState, channel_id: u64, author: u64, content: &str) -> ApiResult<Option<u64>> {
    let Some(ch) = models::load_channel(&state.db, channel_id).await? else { return Ok(None) };
    let mid = state.id();
    sqlx::query("INSERT INTO messages (id, channel_id, author_id, content) VALUES (?, ?, ?, ?)")
        .bind(mid)
        .bind(channel_id)
        .bind(author)
        .bind(content)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?").bind(mid).bind(channel_id).execute(&state.db).await?;
    if let Some(mut msg) = models::load_message(state, channel_id, mid, author).await? {
        msg.server_id = ch.server_id.map(|s| s.to_string());
        let target = target_for(state, &ch).await?;
        state.gateway.dispatch(target.clone(), "MESSAGE_CREATE", &msg);
        crate::embeds::spawn_for_message(state.clone(), channel_id, mid, content.to_owned(), target);
    }
    Ok(Some(mid))
}

fn drop_text(title: &str, content: &str, early: bool) -> String {
    if early {
        format!("**{title}** · early access\n{content}")
    } else {
        format!("**{title}**\n{content}")
    }
}

async fn run_drops(state: &AppState) -> ApiResult<()> {
    // Early access first.
    let early: Vec<(u64, u64, u64, String, String)> = sqlx::query_as(
        "SELECT id, early_channel_id, author_id, title, content FROM content_drops \
         WHERE status = 0 AND early_channel_id IS NOT NULL AND publish_at - INTERVAL early_hours HOUR <= CURRENT_TIMESTAMP(3) \
         AND publish_at > CURRENT_TIMESTAMP(3) LIMIT 50",
    )
    .fetch_all(&state.db)
    .await?;
    for (did, cid, author, title, content) in early {
        let mid = post_as(state, cid, author, &drop_text(&title, &content, true)).await?;
        sqlx::query("UPDATE content_drops SET status = 1, early_message_id = ? WHERE id = ?").bind(mid).bind(did).execute(&state.db).await?;
    }
    let due: Vec<(u64, u64, u64, String, String)> = sqlx::query_as(
        "SELECT id, channel_id, author_id, title, content FROM content_drops WHERE status < 2 AND publish_at <= CURRENT_TIMESTAMP(3) LIMIT 50",
    )
    .fetch_all(&state.db)
    .await?;
    for (did, cid, author, title, content) in due {
        let mid = post_as(state, cid, author, &drop_text(&title, &content, false)).await?;
        sqlx::query("UPDATE content_drops SET status = 2, message_id = ? WHERE id = ?").bind(mid).bind(did).execute(&state.db).await?;
    }
    Ok(())
}

/// Posts drops when they're due and ends subscriptions that ran out.
pub async fn creator_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tick.tick().await;
        if let Err(e) = run_drops(&state).await {
            tracing::warn!("content drops: {e}");
        }
        if let Err(e) = expire_subscriptions(&state).await {
            tracing::warn!("creator subscriptions: {e}");
        }
    }
}

async fn expire_subscriptions(state: &AppState) -> ApiResult<()> {
    // Canceled ones end when the paid month does; active ones end if no renewal came in time.
    let rows: Vec<(u64, u64, Option<u64>)> = sqlx::query_as(
        "SELECT s.server_id, s.user_id, t.role_id FROM creator_subscriptions s JOIN creator_tiers t ON t.id = s.tier_id \
         WHERE (s.status = 'canceled' AND s.current_period_end <= CURRENT_TIMESTAMP(3)) \
            OR (s.status = 'active' AND s.current_period_end <= CURRENT_TIMESTAMP(3) - INTERVAL ? DAY) LIMIT 200",
    )
    .bind(GRACE_DAYS)
    .fetch_all(&state.db)
    .await?;
    for (sid, uid, role) in rows {
        end_subscription(state, sid, uid, role).await?;
    }
    sqlx::query("DELETE FROM creator_tips WHERE NOT paid AND created_at < CURRENT_TIMESTAMP(3) - INTERVAL 1 DAY")
        .execute(&state.db)
        .await?;
    Ok(())
}

// ---------- Dashboard ----------

#[derive(Deserialize)]
pub struct DashQuery {
    days: Option<u32>,
}

/// GET /servers/{id}/creator/dashboard?days=30: growth, engagement, events, and income.
pub async fn dashboard(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Query(q): Query<DashQuery>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    require_manager(&state, sid, user.id).await?;
    let days = q.days.unwrap_or(30).clamp(7, 365);
    let db = &state.db;
    let (members,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE server_id = ?").bind(sid).fetch_one(db).await?;
    let joins: Vec<(chrono::NaiveDate, i64)> = sqlx::query_as(
        "SELECT DATE(joined_at), COUNT(*) FROM members WHERE server_id = ? AND joined_at >= CURRENT_DATE - INTERVAL ? DAY GROUP BY 1 ORDER BY 1",
    )
    .bind(sid)
    .bind(days)
    .fetch_all(db)
    .await?;
    let activity: Vec<(chrono::NaiveDate, i64, i64)> = sqlx::query_as(
        "SELECT DATE(m.created_at), COUNT(*), COUNT(DISTINCT m.author_id) FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE c.server_id = ? AND m.type = 0 AND m.webhook_id IS NULL AND m.created_at >= CURRENT_DATE - INTERVAL ? DAY GROUP BY 1 ORDER BY 1",
    )
    .bind(sid)
    .bind(days)
    .fetch_all(db)
    .await?;
    let (active_members,): (i64,) = sqlx::query_as(
        "SELECT COUNT(DISTINCT m.author_id) FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE c.server_id = ? AND m.type = 0 AND m.created_at >= CURRENT_DATE - INTERVAL ? DAY",
    )
    .bind(sid)
    .bind(days)
    .fetch_one(db)
    .await?;
    let top_channels: Vec<(u64, Option<String>, i64)> = sqlx::query_as(
        "SELECT c.id, c.name, COUNT(*) n FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE c.server_id = ? AND c.type IN (0, 5) AND m.type = 0 AND m.created_at >= CURRENT_DATE - INTERVAL ? DAY GROUP BY c.id, c.name ORDER BY n DESC LIMIT 5",
    )
    .bind(sid)
    .bind(days)
    .fetch_all(db)
    .await?;
    let events: Vec<(u64, String, DateTime<Utc>, u8, i64)> = sqlx::query_as(
        "SELECT e.id, e.name, e.start_at, e.status, (SELECT COUNT(*) FROM scheduled_event_users u WHERE u.event_id = e.id) \
         FROM scheduled_events e WHERE e.server_id = ? AND e.start_at >= CURRENT_DATE - INTERVAL ? DAY ORDER BY e.start_at DESC LIMIT 10",
    )
    .bind(sid)
    .bind(days)
    .fetch_all(db)
    .await?;
    let tiers: Vec<(u64, String, u32, i64)> = sqlx::query_as(
        "SELECT t.id, t.name, t.price_cents, (SELECT COUNT(*) FROM creator_subscriptions s WHERE s.tier_id = t.id AND s.status <> 'ended') \
         FROM creator_tiers t WHERE t.server_id = ? ORDER BY t.position, t.price_cents",
    )
    .bind(sid)
    .fetch_all(db)
    .await?;
    let monthly: i64 = tiers.iter().map(|t| t.2 as i64 * t.3).sum();
    let (tips_total, tips_count): (Option<i64>, i64) = sqlx::query_as(
        "SELECT CAST(SUM(amount_cents) AS SIGNED), COUNT(*) FROM creator_tips WHERE server_id = ? AND paid AND created_at >= CURRENT_DATE - INTERVAL ? DAY",
    )
    .bind(sid)
    .bind(days)
    .fetch_one(db)
    .await?;
    let recent_tips: Vec<(u64, u32, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT user_id, amount_cents, message, created_at FROM creator_tips WHERE server_id = ? AND paid ORDER BY created_at DESC LIMIT 10",
    )
    .bind(sid)
    .fetch_all(db)
    .await?;
    let mut tips_out = Vec::new();
    for (uid, amount, message, at) in recent_tips {
        tips_out.push(json!({ "user": models::load_user(db, uid).await?, "amount_cents": amount, "message": message, "created_at": at }));
    }
    let gross = monthly + tips_total.unwrap_or(0);
    Ok(Json(json!({
        "days": days,
        "members": members,
        "active_members": active_members,
        "joins": joins.iter().map(|(d, n)| json!({ "date": d, "count": n })).collect::<Vec<_>>(),
        "activity": activity.iter().map(|(d, n, a)| json!({ "date": d, "messages": n, "chatters": a })).collect::<Vec<_>>(),
        "top_channels": top_channels.iter().map(|(id, name, n)| json!({ "id": id.to_string(), "name": name, "messages": n })).collect::<Vec<_>>(),
        "events": events.iter().map(|(id, name, at, st, n)| json!({ "id": id.to_string(), "name": name, "start_at": at, "status": st, "interested": n })).collect::<Vec<_>>(),
        "tiers": tiers.iter().map(|(id, name, price, n)| json!({ "id": id.to_string(), "name": name, "price_cents": price, "subscribers": n })).collect::<Vec<_>>(),
        "monthly_cents": monthly,
        "tips_cents": tips_total.unwrap_or(0),
        "tips_count": tips_count,
        "recent_tips": tips_out,
        // What the creator keeps after Phoenix's flat 15%.
        "platform_cut_percent": 15,
        "estimated_net_cents": gross - gross * 15 / 100,
    })))
}
