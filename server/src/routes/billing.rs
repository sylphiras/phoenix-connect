//! Billing: Phoenix Plus, donations, gifts of Plus, subscriptions and history, the Stripe webhook,
//! and the staff revenue page.

use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models;
use crate::payments::{self, Purchase};
use crate::routes::staff::{log, Perm, Staff};
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

/// GET /billing — prices, my Plus, my subscriptions, and recent payments.
pub async fn overview(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let p = &state.cfg.payments;
    let (plus_until,): (Option<DateTime<Utc>>,) = sqlx::query_as("SELECT plus_until FROM users WHERE id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    let subs: Vec<(u64, String, u32, u32, String, String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, kind, quantity, amount_cents, `interval`, title, cancel_at_period_end, current_period_end \
         FROM billing_subscriptions WHERE user_id = ? AND status = 'active' ORDER BY created_at",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let subs: Vec<Value> = subs
        .into_iter()
        .map(|(id, kind, q, a, i, t, c, end)| {
            json!({ "id": id.to_string(), "kind": kind, "quantity": q, "amount_cents": a, "interval": i,
                    "title": t, "cancel_at_period_end": c, "current_period_end": end })
        })
        .collect();
    let history: Vec<(u64, String, String, u32, String, String, Option<DateTime<Utc>>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, kind, title, amount_cents, currency, status, paid_at, created_at FROM payments \
         WHERE user_id = ? AND status IN ('paid', 'refunded') ORDER BY created_at DESC LIMIT 50",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let history: Vec<Value> = history
        .into_iter()
        .map(|(id, kind, title, a, cur, st, paid, at)| {
            json!({ "id": id.to_string(), "kind": kind, "title": title, "amount_cents": a, "currency": cur,
                    "status": st, "paid_at": paid, "created_at": at })
        })
        .collect();
    Ok(Json(json!({
        "enabled": payments::enabled(&state),
        "test_mode": payments::test_mode(&state),
        "currency": p.currency,
        "prices": {
            "plus_monthly_cents": p.plus_monthly_cents,
            "plus_yearly_cents": p.plus_yearly_cents,
            "flare_monthly_cents": p.flare_monthly_cents,
            "plus_flare_discount_percent": p.plus_flare_discount_percent,
            "min_donation_cents": p.min_donation_cents,
        },
        "plus_perks": {
            "message_length": state.cfg.limits.message_length.max(p.plus_message_length),
            "upload_mb": p.plus_upload_mb,
            "normal_upload_mb": state.cfg.storage.max_upload_mb,
            "large_file_days": p.plus_large_file_days,
            "max_servers": p.plus_max_servers,
        },
        "plus": {
            "active": plus_until.is_some_and(|t| t > Utc::now()),
            "until": plus_until,
        },
        "subscriptions": subs,
        "payments": history,
    })))
}

#[derive(Deserialize)]
pub struct PlusBody {
    /// "month" or "year"
    interval: String,
}

/// POST /billing/plus — subscribe to Phoenix Plus.
pub async fn subscribe_plus(State(state): State<AppState>, user: AuthUser, Json(b): Json<PlusBody>) -> ApiResult<Json<payments::Checkout>> {
    let cfg = &state.cfg.payments;
    let (interval, cents, title) = match b.interval.as_str() {
        "month" => ("month", cfg.plus_monthly_cents, "Phoenix Plus (monthly)"),
        "year" => ("year", cfg.plus_yearly_cents, "Phoenix Plus (yearly)"),
        _ => return Err(ApiError::bad("interval must be month or year.")),
    };
    let active: Option<(u64,)> =
        sqlx::query_as("SELECT id FROM billing_subscriptions WHERE user_id = ? AND kind = 'plus' AND status = 'active' AND cancel_at_period_end = FALSE")
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    if active.is_some() {
        return Err(ApiError::Conflict("You already have Phoenix Plus.".into()));
    }
    let p = Purchase {
        kind: "plus".into(),
        ref_id: None,
        quantity: 1,
        unit_cents: cents,
        interval: Some(interval),
        title: title.into(),
        metadata: json!({}),
    };
    Ok(Json(payments::checkout(&state, user.id, p).await?))
}

#[derive(Deserialize)]
pub struct GiftPlusBody {
    #[serde(default, with = "crate::ids::opt_string")]
    gift_to: Option<u64>,
    /// 1 or 12
    months: u32,
    note: Option<String>,
}

/// POST /billing/plus/gift — buy a month or a year of Plus for someone (or as a gift link).
pub async fn gift_plus(State(state): State<AppState>, user: AuthUser, Json(b): Json<GiftPlusBody>) -> ApiResult<Json<payments::Checkout>> {
    let cfg = &state.cfg.payments;
    let cents = match b.months {
        1 => cfg.plus_monthly_cents,
        12 => cfg.plus_yearly_cents,
        _ => return Err(ApiError::bad("Gift 1 or 12 months.")),
    };
    if let Some(to) = b.gift_to {
        if to == user.id {
            return Err(ApiError::bad("That's you! Subscribe instead."));
        }
        models::load_user(&state.db, to).await?.ok_or(ApiError::NotFound("User"))?;
    }
    let mut p = Purchase::one_time(
        "gift_plus",
        None,
        cents,
        if b.months == 1 { "Gift: 1 month of Phoenix Plus" } else { "Gift: 1 year of Phoenix Plus" },
    );
    p.metadata = json!({
        "gift_to": b.gift_to.map(|g| g.to_string()),
        "months": b.months,
        "note": b.note.map(|n| n.chars().take(200).collect::<String>()),
    });
    Ok(Json(payments::checkout(&state, user.id, p).await?))
}

#[derive(Deserialize)]
pub struct DonateBody {
    amount_cents: u32,
    #[serde(default)]
    monthly: bool,
}

/// POST /billing/donate — any amount, once or monthly. Every donor gets the Phoenix Supporter badge.
pub async fn donate(State(state): State<AppState>, user: AuthUser, Json(b): Json<DonateBody>) -> ApiResult<Json<payments::Checkout>> {
    let min = state.cfg.payments.min_donation_cents;
    if b.amount_cents < min {
        return Err(ApiError::bad(format!(
            "The smallest donation is {}.",
            payments::money(min as i64, &state.cfg.payments.currency)
        )));
    }
    let p = Purchase {
        kind: "donation".into(),
        ref_id: None,
        quantity: 1,
        unit_cents: b.amount_cents,
        interval: b.monthly.then_some("month"),
        title: if b.monthly { "Monthly donation to Phoenix".into() } else { "Donation to Phoenix".into() },
        metadata: json!({}),
    };
    Ok(Json(payments::checkout(&state, user.id, p).await?))
}

#[derive(Deserialize)]
pub struct CancelBody {
    /// true to stop at the end of the period, false to keep going after all.
    cancel: bool,
}

/// POST /billing/subscriptions/{subscription_id}/cancel
pub async fn cancel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(sub_id): Path<String>,
    Json(b): Json<CancelBody>,
) -> ApiResult<Json<Value>> {
    let sub = payments::load_subscription(&state, id(&sub_id)?)
        .await?
        .filter(|s| s.user_id == user.id)
        .ok_or(ApiError::NotFound("Subscription"))?;
    payments::set_cancel(&state, &sub, b.cancel).await?;
    Ok(Json(json!({ "ok": true, "cancel_at_period_end": b.cancel, "current_period_end": sub.current_period_end })))
}

/// GET /billing/payments/{payment_id} — whether a checkout finished (the return page asks this).
pub async fn payment(State(state): State<AppState>, user: AuthUser, Path(payment_id): Path<String>) -> ApiResult<Json<Value>> {
    let p = payments::load_payment(&state, id(&payment_id)?)
        .await?
        .filter(|p| p.user_id == user.id)
        .ok_or(ApiError::NotFound("Payment"))?;
    Ok(Json(json!({ "id": p.id.to_string(), "kind": p.kind, "title": p.title, "status": p.status, "amount_cents": p.amount_cents })))
}

/// POST /billing/webhooks/stripe — Stripe tells us money arrived, a renewal happened, and so on.
pub async fn stripe_webhook(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let secret = &state.cfg.payments.stripe_webhook_secret;
    if secret.is_empty() || state.cfg.payments.provider != "stripe" {
        return Err(ApiError::NotFound("Webhook"));
    }
    let sig = headers.get("stripe-signature").and_then(|h| h.to_str().ok()).unwrap_or("");
    if !payments::stripe::verify_signature(secret, sig, &body, Utc::now().timestamp()) {
        return Err(ApiError::bad("Bad signature."));
    }
    let event: Value = serde_json::from_slice(&body).map_err(|_| ApiError::bad("Bad JSON."))?;
    payments::stripe::handle_event(&state, &event).await?;
    Ok(Json(json!({ "received": true })))
}

// ---------- Staff ----------

/// GET /staff/revenue — the money side of the instance.
pub async fn staff_revenue(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewRevenue)?;
    let by_kind: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT kind, COUNT(*), CAST(SUM(amount_cents) AS SIGNED) FROM payments \
         WHERE status = 'paid' AND paid_at > CURRENT_TIMESTAMP(3) - INTERVAL 30 DAY GROUP BY kind ORDER BY 3 DESC",
    )
    .fetch_all(&state.db)
    .await?;
    let (fees, payouts_owed): (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT CAST(SUM(IF(created_at > CURRENT_TIMESTAMP(3) - INTERVAL 30 DAY, fee_cents, 0)) AS SIGNED), \
                CAST(SUM(IF(payout_id IS NULL, net_cents, 0)) AS SIGNED) FROM seller_earnings",
    )
    .fetch_one(&state.db)
    .await?;
    let subs: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT kind, COUNT(*), CAST(SUM(quantity) AS SIGNED) FROM billing_subscriptions WHERE status = 'active' GROUP BY kind",
    )
    .fetch_all(&state.db)
    .await?;
    let (plus_members,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE plus_until > CURRENT_TIMESTAMP(3)")
        .fetch_one(&state.db)
        .await?;
    let (flared_servers,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM servers WHERE flare_count > 0")
        .fetch_one(&state.db)
        .await?;
    let (waiting_payouts,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM seller_payouts WHERE status = 'requested'")
        .fetch_one(&state.db)
        .await?;
    let recent: Vec<(u64, u64, String, String, u32, String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, user_id, kind, title, amount_cents, status, provider_charge, created_at FROM payments \
         WHERE status IN ('paid', 'refunded') ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(&state.db)
    .await?;
    let mut recent_json = Vec::new();
    for (id, uid, kind, title, amount, status, charge, at) in recent {
        let u = models::load_user(&state.db, uid).await?;
        recent_json.push(json!({
            "id": id.to_string(), "user": u, "kind": kind, "title": title, "amount_cents": amount,
            "status": status, "refundable": status == "paid" && charge.as_deref().is_some_and(|c| c.starts_with("pi_") || c.starts_with("test_")),
            "created_at": at,
        }));
    }
    let cfg = &state.cfg.payments;
    Ok(Json(json!({
        "enabled": payments::enabled(&state),
        "provider": if cfg.enabled { cfg.provider.as_str() } else { "off" },
        "currency": cfg.currency,
        "platform_cut_percent": cfg.platform_cut_percent,
        "last_30_days": by_kind.into_iter().map(|(k, n, s)| json!({ "kind": k, "count": n, "cents": s.unwrap_or(0) })).collect::<Vec<_>>(),
        "platform_fees_30_days_cents": fees.unwrap_or(0),
        "owed_to_sellers_cents": payouts_owed.unwrap_or(0),
        "active_subscriptions": subs.into_iter().map(|(k, n, q)| json!({ "kind": k, "count": n, "quantity": q.unwrap_or(0) })).collect::<Vec<_>>(),
        "plus_members": plus_members,
        "flared_servers": flared_servers,
        "waiting_payouts": waiting_payouts,
        "recent": recent_json,
    })))
}

#[derive(Deserialize)]
pub struct GrantBody {
    #[serde(default)]
    plus_months: u32,
    #[serde(default)]
    flares: u32,
    reason: Option<String>,
}

/// POST /staff/users/{user_id}/perks — give someone Plus months or Flares (contest prizes, refunds
/// made good, partners). Always logged.
pub async fn staff_grant(
    State(state): State<AppState>,
    staff: Staff,
    Path(user_id): Path<String>,
    Json(b): Json<GrantBody>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ManageRevenue)?;
    let uid = id(&user_id)?;
    models::load_user(&state.db, uid).await?.ok_or(ApiError::NotFound("User"))?;
    if b.plus_months == 0 && b.flares == 0 {
        return Err(ApiError::bad("Give some Plus months or Flares."));
    }
    if b.plus_months > 24 || b.flares > 30 {
        return Err(ApiError::bad("That's more than staff can give at once (24 months, 30 Flares)."));
    }
    let reason = b.reason.as_deref().map(str::trim).filter(|r| !r.is_empty())
        .ok_or_else(|| ApiError::bad("Say why, for the audit log."))?;
    if b.plus_months > 0 {
        payments::add_plus_months(&state, uid, b.plus_months).await?;
    }
    if b.flares > 0 {
        crate::flares::add_slots(&state, uid, "staff", None, b.flares).await?;
    }
    log(
        &state,
        &staff,
        "perks_give",
        Some(uid),
        None,
        format!("{} months of Plus, {} Flares", b.plus_months, b.flares),
        Some(reason),
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /staff/payments/{payment_id}/refund
pub async fn staff_refund(State(state): State<AppState>, staff: Staff, Path(payment_id): Path<String>) -> ApiResult<Json<Value>> {
    staff.require(Perm::ManageRevenue)?;
    let pid = id(&payment_id)?;
    let row: Option<(u64, String, Option<String>, u32)> =
        sqlx::query_as("SELECT user_id, status, provider_charge, amount_cents FROM payments WHERE id = ?")
            .bind(pid)
            .fetch_optional(&state.db)
            .await?;
    let (uid, status, charge, amount) = row.ok_or(ApiError::NotFound("Payment"))?;
    if status != "paid" {
        return Err(ApiError::bad("Only paid payments can be refunded."));
    }
    match charge.as_deref() {
        Some(c) if c.starts_with("test_") => payments::refunded(&state, pid).await?,
        Some(c) => {
            payments::stripe::refund(&state, c).await?;
            // Stripe's charge.refunded webhook finishes the job; do it now too in case it's slow.
            payments::refunded(&state, pid).await?;
        }
        None => return Err(ApiError::bad("This payment has no charge to refund.")),
    }
    log(&state, &staff, "payment_refund", Some(uid), None, payments::money(amount as i64, &state.cfg.payments.currency), None).await?;
    Ok(Json(json!({ "ok": true })))
}
