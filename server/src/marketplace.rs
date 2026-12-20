//! The creator and app marketplace. Server owners sell paid roles and digital goods, developers
//! sell premium app features; Phoenix keeps a flat platform cut (15% by default) and the seller
//! keeps the rest. Earnings wait out a short hold, then sellers request a payout, and staff send
//! it (through Stripe Connect when Stripe is the provider).
//!
//! [`record_sale`] is the one ledger every seller-facing sale goes through, including the creator
//! tools' subscriptions and tips.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::payments::{self, Payment, Purchase};
use crate::perms;
use crate::routes::id;
use crate::routes::staff::{log, Perm, Staff};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const KINDS: &[&str] = &["digital", "paid_role", "app_premium"];

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct Listing {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::as_string")]
    pub seller_id: u64,
    #[serde(with = "crate::ids::opt_string")]
    pub server_id: Option<u64>,
    #[serde(with = "crate::ids::opt_string")]
    pub app_id: Option<u64>,
    pub kind: String,
    pub name: String,
    pub description: Option<String>,
    pub image_url: Option<String>,
    pub price_cents: u32,
    pub interval: Option<String>,
    #[serde(with = "crate::ids::opt_string")]
    pub role_id: Option<u64>,
    #[serde(skip_serializing)]
    pub unlock_text: Option<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

const LISTING_COLS: &str = "id, seller_id, server_id, app_id, kind, name, description, image_url, price_cents, \
     `interval`, role_id, unlock_text, active, created_at";

async fn load_listing(state: &AppState, lid: u64) -> ApiResult<Listing> {
    sqlx::query_as(&format!("SELECT {LISTING_COLS} FROM listings WHERE id = ?"))
        .bind(lid)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Listing"))
}

// ---------- The ledger ----------

/// Record a sale for a seller: Phoenix's cut, the seller's share, and when it can be paid out.
#[allow(clippy::too_many_arguments)]
pub async fn record_sale(
    state: &AppState,
    payment_id: u64,
    seller_id: u64,
    server_id: Option<u64>,
    listing_id: Option<u64>,
    description: &str,
    gross_cents: u32,
) -> ApiResult<()> {
    let (fee, net) = payments::split(state.cfg.payments.platform_cut_percent, gross_cents);
    let available = Utc::now() + Duration::days(state.cfg.payments.payout_hold_days as i64);
    sqlx::query(
        "INSERT INTO seller_earnings (id, seller_id, server_id, listing_id, payment_id, kind, description, gross_cents, fee_cents, net_cents, available_at) \
         VALUES (?, ?, ?, ?, ?, 'sale', ?, ?, ?, ?, ?)",
    )
    .bind(state.id())
    .bind(seller_id)
    .bind(server_id)
    .bind(listing_id)
    .bind(payment_id)
    .bind(description.chars().take(200).collect::<String>())
    .bind(gross_cents as i64)
    .bind(fee as i64)
    .bind(net as i64)
    .bind(available)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Take a refunded sale back out of the seller's earnings.
pub async fn record_refund(state: &AppState, payment_id: u64) -> ApiResult<()> {
    let sales: Vec<(u64, Option<u64>, Option<u64>, String, i64, i64, i64)> = sqlx::query_as(
        "SELECT seller_id, server_id, listing_id, description, gross_cents, fee_cents, net_cents FROM seller_earnings \
         WHERE payment_id = ? AND kind = 'sale'",
    )
    .bind(payment_id)
    .fetch_all(&state.db)
    .await?;
    for (seller, server, listing, desc, gross, fee, net) in sales {
        sqlx::query(
            "INSERT INTO seller_earnings (id, seller_id, server_id, listing_id, payment_id, kind, description, gross_cents, fee_cents, net_cents, available_at) \
             VALUES (?, ?, ?, ?, ?, 'refund', ?, ?, ?, ?, CURRENT_TIMESTAMP(3))",
        )
        .bind(state.id())
        .bind(seller)
        .bind(server)
        .bind(listing)
        .bind(payment_id)
        .bind(format!("Refund: {desc}").chars().take(200).collect::<String>())
        .bind(-gross)
        .bind(-fee)
        .bind(-net)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

/// Money for a listing (or a renewal of one) arrived.
pub async fn on_paid(state: &AppState, p: &Payment, period_end: Option<DateTime<Utc>>) -> ApiResult<()> {
    let Some(lid) = p.ref_id else { return Ok(()) };
    let l = load_listing(state, lid).await?;
    let ends = period_end.map(|e| e + Duration::days(1));
    sqlx::query(
        "INSERT INTO entitlements (id, user_id, listing_id, payment_id, ends_at) VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE ends_at = VALUES(ends_at), revoked = FALSE, payment_id = VALUES(payment_id)",
    )
    .bind(state.id())
    .bind(p.user_id)
    .bind(lid)
    .bind(p.id)
    .bind(ends)
    .execute(&state.db)
    .await?;
    if let (Some(sid), Some(rid)) = (l.server_id, l.role_id) {
        give_role(state, sid, p.user_id, rid).await?;
    }
    record_sale(state, p.id, l.seller_id, l.server_id, Some(lid), &l.name, p.amount_cents).await?;
    state.gateway.dispatch(
        Target::Users(vec![p.user_id]),
        "ENTITLEMENT_CREATE",
        json!({ "listing_id": lid.to_string(), "ends_at": ends }),
    );
    Ok(())
}

pub async fn on_refund(state: &AppState, p: &Payment) -> ApiResult<()> {
    if let Some(lid) = p.ref_id {
        revoke(state, p.user_id, lid).await?;
    }
    record_refund(state, p.id).await
}

async fn give_role(state: &AppState, sid: u64, uid: u64, rid: u64) -> ApiResult<()> {
    let r = sqlx::query(
        "INSERT IGNORE INTO member_roles (server_id, user_id, role_id) \
         SELECT ?, ?, id FROM roles WHERE id = ? AND server_id = ? AND EXISTS (SELECT 1 FROM members WHERE server_id = ? AND user_id = ?)",
    )
    .bind(sid)
    .bind(uid)
    .bind(rid)
    .bind(sid)
    .bind(sid)
    .bind(uid)
    .execute(&state.db)
    .await?;
    if r.rows_affected() > 0 {
        member_changed(state, sid, uid).await?;
    }
    Ok(())
}

async fn member_changed(state: &AppState, sid: u64, uid: u64) -> ApiResult<()> {
    if let Some(m) = models::load_member(&state.db, sid, uid).await? {
        state.gateway.dispatch(Target::Server(sid), "MEMBER_UPDATE", &m);
    }
    Ok(())
}

async fn revoke(state: &AppState, uid: u64, lid: u64) -> ApiResult<()> {
    sqlx::query("UPDATE entitlements SET revoked = TRUE WHERE user_id = ? AND listing_id = ?")
        .bind(uid)
        .bind(lid)
        .execute(&state.db)
        .await?;
    let l = load_listing(state, lid).await?;
    if let (Some(sid), Some(rid)) = (l.server_id, l.role_id) {
        let r = sqlx::query("DELETE FROM member_roles WHERE server_id = ? AND user_id = ? AND role_id = ?")
            .bind(sid)
            .bind(uid)
            .bind(rid)
            .execute(&state.db)
            .await?;
        if r.rows_affected() > 0 {
            member_changed(state, sid, uid).await?;
        }
    }
    Ok(())
}

/// Paid roles whose subscription ran out.
pub async fn sweep(state: &AppState) -> ApiResult<()> {
    let ended: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT user_id, listing_id FROM entitlements WHERE revoked = FALSE AND ends_at IS NOT NULL AND ends_at < CURRENT_TIMESTAMP(3)",
    )
    .fetch_all(&state.db)
    .await?;
    for (uid, lid) in ended {
        revoke(state, uid, lid).await?;
    }
    Ok(())
}

// ---------- Listings ----------

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default, with = "crate::ids::opt_string")]
    server_id: Option<u64>,
    #[serde(default, with = "crate::ids::opt_string")]
    app_id: Option<u64>,
}

/// GET /marketplace?server_id= or ?app_id= — what's for sale, and what I already have.
pub async fn list(State(state): State<AppState>, user: AuthUser, Query(q): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let (cond, arg) = match (q.server_id, q.app_id) {
        (Some(s), _) => {
            perms::server_perms(&state.db, s, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
            ("server_id = ?", s)
        }
        (None, Some(a)) => ("app_id = ?", a),
        (None, None) => ("seller_id = ?", user.id),
    };
    let mine = q.server_id.is_none() && q.app_id.is_none();
    let rows: Vec<Listing> = sqlx::query_as(&format!(
        "SELECT {LISTING_COLS} FROM listings WHERE {cond} {} ORDER BY price_cents, id",
        if mine { "" } else { "AND active = TRUE" }
    ))
    .bind(arg)
    .fetch_all(&state.db)
    .await?;
    let owned: Vec<(u64,)> = sqlx::query_as(
        "SELECT listing_id FROM entitlements WHERE user_id = ? AND revoked = FALSE AND (ends_at IS NULL OR ends_at > CURRENT_TIMESTAMP(3))",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let owned: std::collections::HashSet<u64> = owned.into_iter().map(|r| r.0).collect();
    let listings: Vec<Value> = rows
        .into_iter()
        .map(|l| {
            let mut v = serde_json::to_value(&l).unwrap_or_default();
            let has = owned.contains(&l.id);
            v["owned"] = json!(has);
            if has || l.seller_id == user.id {
                v["unlock_text"] = json!(l.unlock_text);
            }
            v
        })
        .collect();
    Ok(Json(json!({
        "listings": listings,
        "enabled": payments::enabled(&state),
        "platform_cut_percent": state.cfg.payments.platform_cut_percent,
        "currency": state.cfg.payments.currency,
    })))
}

#[derive(Deserialize)]
pub struct ListingBody {
    #[serde(default, with = "crate::ids::opt_string")]
    server_id: Option<u64>,
    #[serde(default, with = "crate::ids::opt_string")]
    app_id: Option<u64>,
    kind: Option<String>,
    name: Option<String>,
    description: Option<String>,
    image_url: Option<String>,
    price_cents: Option<u32>,
    /// "month" or null.
    interval: Option<String>,
    #[serde(default, with = "crate::ids::opt_string")]
    role_id: Option<u64>,
    unlock_text: Option<String>,
    active: Option<bool>,
}

fn clean(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| s.trim().chars().take(max).collect::<String>()).filter(|s| !s.is_empty())
}

fn check_price(cents: u32) -> ApiResult<()> {
    if !(99..=50_000).contains(&cents) {
        return Err(ApiError::bad("Prices can be from 0.99 to 500.00."));
    }
    Ok(())
}

/// Selling in a server needs Manage Server; selling a role also needs Manage Roles.
/// Selling a role also needs Manage Roles, and the role must be below the seller's highest role.
async fn check_server_seller(state: &AppState, sid: u64, user: &AuthUser, role: Option<u64>) -> ApiResult<()> {
    let p = perms::server_perms(&state.db, sid, user.id).await?.ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_SERVER, "sell things in this server")?;
    if let Some(rid) = role {
        perms::require(p, perms::MANAGE_ROLES, "sell roles")?;
        if rid == sid {
            return Err(ApiError::bad("Pick a role other than @everyone."));
        }
        let r = crate::routes::servers::load_role(state, sid, rid).await?;
        crate::routes::servers::check_role_edit(state, sid, user, r.position, Some(r.permissions)).await?;
    }
    Ok(())
}

/// POST /marketplace/listings
pub async fn create(State(state): State<AppState>, user: AuthUser, Json(b): Json<ListingBody>) -> ApiResult<Json<Listing>> {
    payments::require_enabled(&state)?;
    let kind = b.kind.unwrap_or_else(|| "digital".into());
    if !KINDS.contains(&kind.as_str()) {
        return Err(ApiError::bad("kind must be digital, paid_role or app_premium."));
    }
    let name = clean(b.name, 100).ok_or_else(|| ApiError::bad("Give it a name."))?;
    let price = b.price_cents.unwrap_or(0);
    check_price(price)?;
    let interval = match b.interval.as_deref() {
        None | Some("") => None,
        Some("month") => Some("month"),
        _ => return Err(ApiError::bad("interval must be month or empty.")),
    };
    match kind.as_str() {
        "paid_role" => {
            let sid = b.server_id.ok_or_else(|| ApiError::bad("Paid roles are sold in a server."))?;
            if b.role_id.is_none() {
                return Err(ApiError::bad("Pick the role buyers get."));
            }
            check_server_seller(&state, sid, &user, b.role_id).await?;
        }
        "app_premium" => {
            if b.app_id.is_none() {
                return Err(ApiError::bad("App premium listings need an app_id."));
            }
        }
        _ => {
            if let Some(sid) = b.server_id {
                check_server_seller(&state, sid, &user, None).await?;
            }
        }
    }
    let lid = state.id();
    sqlx::query(
        "INSERT INTO listings (id, seller_id, server_id, app_id, kind, name, description, image_url, price_cents, `interval`, role_id, unlock_text) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(lid)
    .bind(user.id)
    .bind(b.server_id)
    .bind(b.app_id)
    .bind(&kind)
    .bind(&name)
    .bind(clean(b.description, 1000))
    .bind(clean(b.image_url, 512))
    .bind(price)
    .bind(interval)
    .bind(if kind == "paid_role" { b.role_id } else { None })
    .bind(clean(b.unlock_text, 4000))
    .execute(&state.db)
    .await?;
    Ok(Json(load_listing(&state, lid).await?))
}

/// PATCH /marketplace/listings/{listing_id} — the seller changes the name, text, price or pauses it.
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(listing_id): Path<String>,
    Json(b): Json<ListingBody>,
) -> ApiResult<Json<Listing>> {
    let mut l = load_listing(&state, id(&listing_id)?).await?;
    if l.seller_id != user.id {
        return Err(ApiError::forbidden("That isn't your listing."));
    }
    if let Some(n) = clean(b.name, 100) {
        l.name = n;
    }
    if b.description.is_some() {
        l.description = clean(b.description, 1000);
    }
    if b.image_url.is_some() {
        l.image_url = clean(b.image_url, 512);
    }
    if let Some(p) = b.price_cents {
        check_price(p)?;
        l.price_cents = p;
    }
    if b.unlock_text.is_some() {
        l.unlock_text = clean(b.unlock_text, 4000);
    }
    if let Some(a) = b.active {
        l.active = a;
    }
    sqlx::query("UPDATE listings SET name = ?, description = ?, image_url = ?, price_cents = ?, unlock_text = ?, active = ? WHERE id = ?")
        .bind(&l.name)
        .bind(&l.description)
        .bind(&l.image_url)
        .bind(l.price_cents)
        .bind(&l.unlock_text)
        .bind(l.active)
        .bind(l.id)
        .execute(&state.db)
        .await?;
    Ok(Json(l))
}

/// POST /marketplace/listings/{listing_id}/purchase
pub async fn purchase(State(state): State<AppState>, user: AuthUser, Path(listing_id): Path<String>) -> ApiResult<Json<payments::Checkout>> {
    let l = load_listing(&state, id(&listing_id)?).await?;
    if !l.active {
        return Err(ApiError::bad("That isn't for sale right now."));
    }
    if l.seller_id == user.id {
        return Err(ApiError::bad("You can't buy your own listing."));
    }
    if let Some(sid) = l.server_id {
        perms::server_perms(&state.db, sid, user.id)
            .await?
            .ok_or_else(|| ApiError::bad("Join the server first."))?;
    }
    let has: Option<(u64,)> = sqlx::query_as(
        "SELECT id FROM entitlements WHERE user_id = ? AND listing_id = ? AND revoked = FALSE AND (ends_at IS NULL OR ends_at > CURRENT_TIMESTAMP(3))",
    )
    .bind(user.id)
    .bind(l.id)
    .fetch_optional(&state.db)
    .await?;
    if has.is_some() {
        return Err(ApiError::Conflict("You already have this.".into()));
    }
    let p = Purchase {
        kind: "listing".into(),
        ref_id: Some(l.id),
        quantity: 1,
        unit_cents: l.price_cents,
        interval: l.interval.as_deref().map(|_| "month"),
        title: l.name.clone(),
        metadata: json!({}),
    };
    Ok(Json(payments::checkout(&state, user.id, p).await?))
}

/// GET /users/@me/entitlements
pub async fn my_entitlements(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(u64, DateTime<Utc>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT listing_id, starts_at, ends_at FROM entitlements WHERE user_id = ? AND revoked = FALSE \
         AND (ends_at IS NULL OR ends_at > CURRENT_TIMESTAMP(3)) ORDER BY starts_at DESC",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (lid, starts, ends) in rows {
        if let Ok(l) = load_listing(&state, lid).await {
            let mut v = serde_json::to_value(&l).unwrap_or_default();
            v["unlock_text"] = json!(l.unlock_text);
            out.push(json!({ "listing": v, "starts_at": starts, "ends_at": ends }));
        }
    }
    Ok(Json(json!({ "entitlements": out })))
}

#[derive(Deserialize)]
pub struct CheckQuery {
    #[serde(with = "crate::ids::as_string")]
    user_id: u64,
}

/// GET /marketplace/listings/{listing_id}/entitlements?user_id= — for the seller (or their bot):
/// does this person have it?
pub async fn check(
    State(state): State<AppState>,
    user: AuthUser,
    Path(listing_id): Path<String>,
    Query(q): Query<CheckQuery>,
) -> ApiResult<Json<Value>> {
    let l = load_listing(&state, id(&listing_id)?).await?;
    if l.seller_id != user.id {
        return Err(ApiError::forbidden("Only the seller can check this."));
    }
    let row: Option<(Option<DateTime<Utc>>,)> = sqlx::query_as(
        "SELECT ends_at FROM entitlements WHERE user_id = ? AND listing_id = ? AND revoked = FALSE \
         AND (ends_at IS NULL OR ends_at > CURRENT_TIMESTAMP(3))",
    )
    .bind(q.user_id)
    .bind(l.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(json!({ "entitled": row.is_some(), "ends_at": row.and_then(|r| r.0) })))
}

// ---------- Earnings and payouts ----------

async fn balances(state: &AppState, uid: u64) -> ApiResult<(i64, i64, i64)> {
    let (pending, available, lifetime): (Option<i64>, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT CAST(SUM(IF(payout_id IS NULL AND available_at > CURRENT_TIMESTAMP(3), net_cents, 0)) AS SIGNED), \
                CAST(SUM(IF(payout_id IS NULL AND available_at <= CURRENT_TIMESTAMP(3), net_cents, 0)) AS SIGNED), \
                CAST(SUM(net_cents) AS SIGNED) \
         FROM seller_earnings WHERE seller_id = ?",
    )
    .bind(uid)
    .fetch_one(&state.db)
    .await?;
    Ok((pending.unwrap_or(0), available.unwrap_or(0), lifetime.unwrap_or(0)))
}

/// GET /users/@me/earnings
pub async fn earnings(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let (pending, available, lifetime) = balances(&state, user.id).await?;
    let recent: Vec<(u64, String, String, i64, i64, i64, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, kind, description, gross_cents, fee_cents, net_cents, available_at, created_at FROM seller_earnings \
         WHERE seller_id = ? ORDER BY created_at DESC LIMIT 50",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let recent: Vec<Value> = recent
        .into_iter()
        .map(|(id, kind, desc, gross, fee, net, avail, at)| {
            json!({ "id": id.to_string(), "kind": kind, "description": desc, "gross_cents": gross,
                    "fee_cents": fee, "net_cents": net, "available_at": avail, "created_at": at })
        })
        .collect();
    let payouts: Vec<(u64, u32, String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, amount_cents, status, note, requested_at FROM seller_payouts WHERE seller_id = ? ORDER BY requested_at DESC LIMIT 20",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let payouts: Vec<Value> = payouts
        .into_iter()
        .map(|(id, a, s, n, at)| json!({ "id": id.to_string(), "amount_cents": a, "status": s, "note": n, "requested_at": at }))
        .collect();
    let account: Option<(bool,)> = sqlx::query_as("SELECT ready FROM payout_accounts WHERE user_id = ?")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    Ok(Json(json!({
        "pending_cents": pending,
        "available_cents": available,
        "lifetime_cents": lifetime,
        "currency": state.cfg.payments.currency,
        "platform_cut_percent": state.cfg.payments.platform_cut_percent,
        "hold_days": state.cfg.payments.payout_hold_days,
        "min_payout_cents": state.cfg.payments.min_payout_cents,
        "payout_account": account.map(|a| json!({ "ready": a.0 })),
        "recent": recent,
        "payouts": payouts,
    })))
}

/// POST /users/@me/payout-account — set up where payouts go. Returns Stripe's onboarding link.
pub async fn payout_account(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    payments::require_enabled(&state)?;
    if payments::test_mode(&state) {
        sqlx::query(
            "INSERT INTO payout_accounts (user_id, provider, account_id, ready) VALUES (?, 'test', ?, TRUE) \
             ON DUPLICATE KEY UPDATE ready = TRUE",
        )
        .bind(user.id)
        .bind(format!("test_acct_{}", user.id))
        .execute(&state.db)
        .await?;
        return Ok(Json(json!({ "ready": true })));
    }
    let existing: Option<(String, bool)> = sqlx::query_as("SELECT account_id, ready FROM payout_accounts WHERE user_id = ?")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    let acct = match existing {
        Some((a, _)) => a,
        None => {
            let (email,): (String,) = sqlx::query_as("SELECT email FROM users WHERE id = ?")
                .bind(user.id)
                .fetch_one(&state.db)
                .await?;
            let a = payments::stripe::create_account(&state, &email).await?;
            sqlx::query("INSERT INTO payout_accounts (user_id, provider, account_id) VALUES (?, 'stripe', ?)")
                .bind(user.id)
                .bind(&a)
                .execute(&state.db)
                .await?;
            a
        }
    };
    let ready = payments::stripe::account_ready(&state, &acct).await.unwrap_or(false);
    sqlx::query("UPDATE payout_accounts SET ready = ? WHERE user_id = ?")
        .bind(ready)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    if ready {
        return Ok(Json(json!({ "ready": true })));
    }
    let url = payments::stripe::onboarding_link(&state, &acct).await?;
    Ok(Json(json!({ "ready": false, "url": url })))
}

/// POST /users/@me/payouts — ask for everything available to be paid out.
pub async fn request_payout(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    payments::require_enabled(&state)?;
    let ready: Option<(bool,)> = sqlx::query_as("SELECT ready FROM payout_accounts WHERE user_id = ?")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    if !ready.is_some_and(|r| r.0) {
        return Err(ApiError::bad("Set up your payout account first."));
    }
    let open: Option<(u64,)> = sqlx::query_as("SELECT id FROM seller_payouts WHERE seller_id = ? AND status = 'requested'")
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    if open.is_some() {
        return Err(ApiError::Conflict("You already have a payout waiting.".into()));
    }
    let (_, available, _) = balances(&state, user.id).await?;
    let min = state.cfg.payments.min_payout_cents as i64;
    if available < min {
        return Err(ApiError::bad(format!(
            "You can ask for a payout once you have {} available.",
            payments::money(min, &state.cfg.payments.currency)
        )));
    }
    let pid = state.id();
    sqlx::query("INSERT INTO seller_payouts (id, seller_id, amount_cents, currency) VALUES (?, ?, ?, ?)")
        .bind(pid)
        .bind(user.id)
        .bind(available)
        .bind(&state.cfg.payments.currency)
        .execute(&state.db)
        .await?;
    sqlx::query(
        "UPDATE seller_earnings SET payout_id = ? WHERE seller_id = ? AND payout_id IS NULL AND available_at <= CURRENT_TIMESTAMP(3)",
    )
    .bind(pid)
    .bind(user.id)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({ "id": pid.to_string(), "amount_cents": available, "status": "requested" })))
}

/// GET /staff/payouts
pub async fn staff_payouts(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewRevenue)?;
    let rows: Vec<(u64, u64, u32, String, String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, seller_id, amount_cents, currency, status, note, requested_at FROM seller_payouts \
         ORDER BY status = 'requested' DESC, requested_at DESC LIMIT 100",
    )
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (id, seller, amount, cur, status, note, at) in rows {
        out.push(json!({
            "id": id.to_string(), "seller": models::load_user(&state.db, seller).await?, "amount_cents": amount,
            "currency": cur, "status": status, "note": note, "requested_at": at,
        }));
    }
    Ok(Json(json!({ "payouts": out })))
}

#[derive(Deserialize)]
pub struct DecideBody {
    /// "pay" or "reject"
    action: String,
    note: Option<String>,
}

/// POST /staff/payouts/{payout_id} — send a payout (through Stripe Connect), or turn it down.
pub async fn staff_decide(
    State(state): State<AppState>,
    staff: Staff,
    Path(payout_id): Path<String>,
    Json(b): Json<DecideBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ManageRevenue)?;
    let pid = id(&payout_id)?;
    let row: Option<(u64, u32, String)> = sqlx::query_as("SELECT seller_id, amount_cents, status FROM seller_payouts WHERE id = ?")
        .bind(pid)
        .fetch_optional(&state.db)
        .await?;
    let (seller, amount, status) = row.ok_or(ApiError::NotFound("Payout"))?;
    if status != "requested" {
        return Err(ApiError::bad("That payout has already been handled."));
    }
    let note = clean(b.note, 300);
    let (new_status, provider_ref) = match b.action.as_str() {
        "reject" => {
            // The money goes back into the seller's available balance.
            sqlx::query("UPDATE seller_earnings SET payout_id = NULL WHERE payout_id = ?")
                .bind(pid)
                .execute(&state.db)
                .await?;
            ("rejected", None)
        }
        "pay" => {
            let acct: Option<(String, String)> = sqlx::query_as("SELECT provider, account_id FROM payout_accounts WHERE user_id = ?")
                .bind(seller)
                .fetch_optional(&state.db)
                .await?;
            let (provider, acct) = acct.ok_or_else(|| ApiError::bad("The seller has no payout account."))?;
            if provider == "stripe" {
                match payments::stripe::transfer(&state, &acct, amount, "Phoenix Connect payout", &format!("payout-{pid}")).await {
                    Ok(t) => ("paid", Some(t)),
                    Err(e) => {
                        sqlx::query("UPDATE seller_payouts SET status = 'failed', note = ? WHERE id = ?")
                            .bind(e.to_string())
                            .bind(pid)
                            .execute(&state.db)
                            .await?;
                        sqlx::query("UPDATE seller_earnings SET payout_id = NULL WHERE payout_id = ?")
                            .bind(pid)
                            .execute(&state.db)
                            .await?;
                        return Err(e);
                    }
                }
            } else {
                ("paid", Some(format!("test_transfer_{pid}")))
            }
        }
        _ => return Err(ApiError::bad("action must be pay or reject.")),
    };
    sqlx::query(
        "UPDATE seller_payouts SET status = ?, provider_ref = ?, note = ?, decided_by = ?, decided_at = CURRENT_TIMESTAMP(3) WHERE id = ?",
    )
    .bind(new_status)
    .bind(&provider_ref)
    .bind(&note)
    .bind(staff.user.id)
    .bind(pid)
    .execute(&state.db)
    .await?;
    log(
        &state,
        &staff,
        &format!("payout_{new_status}"),
        Some(seller),
        None,
        payments::money(amount as i64, &state.cfg.payments.currency),
        note.as_deref(),
    )
    .await?;
    Ok(Json(json!({ "id": pid.to_string(), "status": new_status })))
}
