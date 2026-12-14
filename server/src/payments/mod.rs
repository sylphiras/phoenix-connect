//! One payments layer for everything that costs money: Phoenix Plus, Flares, the Phoenix Shop,
//! donations, gifts, and creator and app sales.
//!
//! Features never talk to the processor directly. They call [`checkout`] with a [`Purchase`],
//! send the browser to the URL it returns, and get called back from [`fulfill`] once the money
//! has actually arrived (a webhook from Stripe, or straight away with the `test` provider).
//! Anything recurring gets a row in `billing_subscriptions`; renewals and endings flow through
//! [`renew`] and [`end_subscription`].
//!
//! Payments are off by default (`[payments] enabled = false`), and every paid feature hides itself.

pub mod stripe;

use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::state::AppState;
use chrono::{DateTime, Duration, Months, Utc};
use serde::Serialize;
use serde_json::{json, Value};

/// Is taking money switched on and set up?
pub fn enabled(state: &AppState) -> bool {
    let p = &state.cfg.payments;
    p.enabled
        && match p.provider.as_str() {
            "test" => true,
            "stripe" => !p.stripe_secret_key.is_empty(),
            _ => false,
        }
}

pub fn test_mode(state: &AppState) -> bool {
    enabled(state) && state.cfg.payments.provider == "test"
}

pub fn require_enabled(state: &AppState) -> ApiResult<()> {
    if enabled(state) {
        Ok(())
    } else {
        Err(ApiError::bad("Payments aren't turned on for this Phoenix server."))
    }
}

/// Something someone wants to buy.
#[derive(Debug, Clone)]
pub struct Purchase {
    /// plus, flares, donation, shop_item, gift_plus, listing, or creator_* (Phase 6 creator tools).
    pub kind: String,
    pub ref_id: Option<u64>,
    pub quantity: u32,
    /// Price of one, in the smallest currency unit.
    pub unit_cents: u32,
    /// "month" or "year" for subscriptions.
    pub interval: Option<&'static str>,
    /// Shown on the checkout page and in billing history.
    pub title: String,
    /// Extra details the kind needs at fulfillment (gift recipient, note, ...).
    pub metadata: Value,
}

impl Purchase {
    pub fn one_time(kind: &str, ref_id: Option<u64>, cents: u32, title: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            ref_id,
            quantity: 1,
            unit_cents: cents,
            interval: None,
            title: title.into(),
            metadata: json!({}),
        }
    }

    pub fn total(&self) -> u32 {
        self.unit_cents.saturating_mul(self.quantity.max(1))
    }
}

/// What the client does next: go to the processor's page, or nothing (already done).
#[derive(Serialize)]
pub struct Checkout {
    #[serde(with = "crate::ids::as_string")]
    pub payment_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub completed: bool,
}

/// Start paying for something. Creates a pending payment, then either returns the processor's
/// checkout URL or, with the test provider, completes it on the spot.
pub async fn checkout(state: &AppState, user_id: u64, p: Purchase) -> ApiResult<Checkout> {
    require_enabled(state)?;
    if p.total() < 50 {
        return Err(ApiError::bad("That's below the smallest amount that can be charged."));
    }
    if p.total() > 1_000_000 {
        return Err(ApiError::bad("That's more than one purchase can be."));
    }
    let cfg = &state.cfg.payments;
    let id = state.id();
    sqlx::query(
        "INSERT INTO payments (id, user_id, kind, ref_id, quantity, amount_cents, currency, recurring, title, provider, metadata) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(user_id)
    .bind(&p.kind)
    .bind(p.ref_id)
    .bind(p.quantity.max(1))
    .bind(p.total())
    .bind(&cfg.currency)
    .bind(p.interval)
    .bind(trim(&p.title, 200))
    .bind(&cfg.provider)
    .bind(p.metadata.to_string())
    .execute(&state.db)
    .await?;

    if test_mode(state) {
        let sub_ref = p.interval.map(|_| format!("test_sub_{id}"));
        mark_paid(state, id, sub_ref, Some(format!("test_charge_{id}")), None).await?;
        return Ok(Checkout { payment_id: id, url: None, completed: true });
    }

    let (email,): (String,) = sqlx::query_as("SELECT email FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    let (session, url) = stripe::create_checkout(state, id, &p, &email).await?;
    sqlx::query("UPDATE payments SET provider_ref = ? WHERE id = ?")
        .bind(&session)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Checkout { payment_id: id, url: Some(url), completed: false })
}

fn trim(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

#[derive(sqlx::FromRow, Debug, Clone)]
pub struct Payment {
    pub id: u64,
    pub user_id: u64,
    pub kind: String,
    pub ref_id: Option<u64>,
    pub quantity: u32,
    pub amount_cents: u32,
    pub currency: String,
    pub recurring: Option<String>,
    pub title: String,
    pub status: String,
    pub metadata: Option<String>,
}

impl Payment {
    pub fn meta(&self) -> Value {
        self.metadata
            .as_deref()
            .and_then(|m| serde_json::from_str(m).ok())
            .unwrap_or_else(|| json!({}))
    }
}

const PAYMENT_COLS: &str =
    "id, user_id, kind, ref_id, quantity, amount_cents, currency, recurring, title, status, metadata";

pub async fn load_payment(state: &AppState, id: u64) -> ApiResult<Option<Payment>> {
    Ok(sqlx::query_as(&format!("SELECT {PAYMENT_COLS} FROM payments WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?)
}

fn period_after(from: DateTime<Utc>, interval: &str) -> DateTime<Utc> {
    let months = if interval == "year" { 12 } else { 1 };
    from.checked_add_months(Months::new(months)).unwrap_or(from + Duration::days(30 * months as i64))
}

/// The money for a payment arrived. Safe to call more than once: only the first call fulfills.
/// `sub_ref` is the processor's subscription id for recurring purchases.
pub async fn mark_paid(
    state: &AppState,
    payment_id: u64,
    sub_ref: Option<String>,
    charge_ref: Option<String>,
    period_end: Option<DateTime<Utc>>,
) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE payments SET status = 'paid', paid_at = CURRENT_TIMESTAMP(3), provider_charge = COALESCE(?, provider_charge) \
         WHERE id = ? AND status IN ('pending', 'expired')",
    )
    .bind(&charge_ref)
    .bind(payment_id)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(());
    }
    let p = load_payment(state, payment_id).await?.ok_or(ApiError::NotFound("Payment"))?;
    let mut sub_id = None;
    if let Some(interval) = p.recurring.as_deref() {
        let id = state.id();
        let end = period_end.unwrap_or_else(|| period_after(Utc::now(), interval));
        sqlx::query(
            "INSERT INTO billing_subscriptions (id, user_id, kind, ref_id, quantity, amount_cents, currency, `interval`, title, current_period_end, provider, provider_ref, payment_id) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(p.user_id)
        .bind(&p.kind)
        .bind(p.ref_id)
        .bind(p.quantity)
        .bind(p.amount_cents)
        .bind(&p.currency)
        .bind(interval)
        .bind(&p.title)
        .bind(end)
        .bind(&state.cfg.payments.provider)
        .bind(&sub_ref)
        .bind(payment_id)
        .execute(&state.db)
        .await?;
        sqlx::query("UPDATE payments SET subscription_id = ? WHERE id = ?")
            .bind(id)
            .bind(payment_id)
            .execute(&state.db)
            .await?;
        sub_id = Some((id, end));
    }
    if let Err(e) = fulfill(state, &p, sub_id).await {
        tracing::error!("fulfilling payment {payment_id} ({}): {e}", p.kind);
        return Err(e);
    }
    state.gateway.dispatch(
        Target::Users(vec![p.user_id]),
        "BILLING_UPDATE",
        json!({ "payment_id": payment_id.to_string(), "kind": p.kind, "status": "paid" }),
    );
    Ok(())
}

/// Give the buyer what they paid for.
async fn fulfill(state: &AppState, p: &Payment, sub: Option<(u64, DateTime<Utc>)>) -> ApiResult<()> {
    let meta = p.meta();
    match p.kind.as_str() {
        "plus" => {
            let until = sub.map(|s| s.1).unwrap_or_else(|| period_after(Utc::now(), "month"));
            extend_plus_to(state, p.user_id, until).await?;
        }
        "gift_plus" => {
            crate::shop::create_gift(state, p, &meta).await?;
        }
        "donation" => {
            grant_badge(state, p.user_id, "supporter", None).await?;
        }
        "flares" => {
            if let Some((sid, _)) = sub {
                crate::flares::add_slots(state, p.user_id, "subscription", Some(sid), p.quantity).await?;
            }
        }
        "shop_item" => {
            if meta.get("gift_to").is_some() {
                crate::shop::create_gift(state, p, &meta).await?;
            } else if let Some(item) = p.ref_id {
                crate::shop::grant_item(state, p.user_id, item, "purchase", None).await?;
            }
        }
        "listing" => {
            crate::marketplace::on_paid(state, p, sub.map(|s| s.1)).await?;
        }
        k if k.starts_with("creator_") => {
            crate::creator_hooks::on_paid(state, p.id, p.user_id, k, p.ref_id, p.amount_cents).await?;
        }
        other => tracing::warn!("payment {} has unknown kind {other}", p.id),
    }
    Ok(())
}

#[derive(sqlx::FromRow, Debug, Clone)]
pub struct Subscription {
    pub id: u64,
    pub user_id: u64,
    pub kind: String,
    pub ref_id: Option<u64>,
    pub quantity: u32,
    pub amount_cents: u32,
    pub currency: String,
    pub interval: String,
    pub title: String,
    pub status: String,
    pub cancel_at_period_end: bool,
    pub current_period_end: DateTime<Utc>,
    pub provider_ref: Option<String>,
}

const SUB_COLS: &str = "id, user_id, kind, ref_id, quantity, amount_cents, currency, `interval`, title, status, \
     cancel_at_period_end, current_period_end, provider_ref";

pub async fn load_subscription(state: &AppState, id: u64) -> ApiResult<Option<Subscription>> {
    Ok(sqlx::query_as(&format!("SELECT {SUB_COLS} FROM billing_subscriptions WHERE id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?)
}

pub async fn subscription_by_ref(state: &AppState, r: &str) -> ApiResult<Option<Subscription>> {
    Ok(sqlx::query_as(&format!("SELECT {SUB_COLS} FROM billing_subscriptions WHERE provider_ref = ?"))
        .bind(r)
        .fetch_optional(&state.db)
        .await?)
}

/// A subscription was charged for another period.
pub async fn renew(
    state: &AppState,
    sub: &Subscription,
    period_end: DateTime<Utc>,
    charge_ref: Option<String>,
) -> ApiResult<()> {
    if sub.status != "active" {
        return Ok(());
    }
    if let Some(c) = &charge_ref {
        let seen: Option<(u64,)> = sqlx::query_as("SELECT id FROM payments WHERE provider_charge = ?")
            .bind(c)
            .fetch_optional(&state.db)
            .await?;
        if seen.is_some() {
            return Ok(());
        }
    }
    let pid = state.id();
    sqlx::query(
        "INSERT INTO payments (id, user_id, kind, ref_id, quantity, amount_cents, currency, recurring, title, status, provider, provider_charge, subscription_id, paid_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'paid', ?, ?, ?, CURRENT_TIMESTAMP(3))",
    )
    .bind(pid)
    .bind(sub.user_id)
    .bind(&sub.kind)
    .bind(sub.ref_id)
    .bind(sub.quantity)
    .bind(sub.amount_cents)
    .bind(&sub.currency)
    .bind(&sub.interval)
    .bind(&sub.title)
    .bind(&state.cfg.payments.provider)
    .bind(&charge_ref)
    .bind(sub.id)
    .execute(&state.db)
    .await?;
    sqlx::query("UPDATE billing_subscriptions SET current_period_end = GREATEST(current_period_end, ?) WHERE id = ?")
        .bind(period_end)
        .bind(sub.id)
        .execute(&state.db)
        .await?;
    match sub.kind.as_str() {
        "plus" => extend_plus_to(state, sub.user_id, period_end).await?,
        "donation" => grant_badge(state, sub.user_id, "supporter", None).await?,
        "listing" => {
            if let Some(p) = load_payment(state, pid).await? {
                crate::marketplace::on_paid(state, &p, Some(period_end)).await?;
            }
        }
        k if k.starts_with("creator_") => {
            crate::creator_hooks::on_paid(state, pid, sub.user_id, k, sub.ref_id, sub.amount_cents).await?;
        }
        _ => {}
    }
    Ok(())
}

/// A subscription stopped (cancelled and its time ran out, or payment failed for good).
pub async fn end_subscription(state: &AppState, sub: &Subscription) -> ApiResult<()> {
    let done = sqlx::query(
        "UPDATE billing_subscriptions SET status = 'ended', ended_at = CURRENT_TIMESTAMP(3) WHERE id = ? AND status = 'active'",
    )
    .bind(sub.id)
    .execute(&state.db)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(());
    }
    match sub.kind.as_str() {
        "flares" => crate::flares::remove_subscription_slots(state, sub.id).await?,
        k if k.starts_with("creator_") => {
            crate::creator_hooks::on_subscription_ended(state, sub.user_id, k, sub.ref_id).await?;
        }
        // Plus runs out on its own at plus_until; listings at their entitlement's end.
        _ => {}
    }
    state.gateway.dispatch(
        Target::Users(vec![sub.user_id]),
        "BILLING_UPDATE",
        json!({ "subscription_id": sub.id.to_string(), "kind": sub.kind, "status": "ended" }),
    );
    Ok(())
}

/// Ask for a subscription to stop at the end of the period that's already paid for (or undo that).
pub async fn set_cancel(state: &AppState, sub: &Subscription, cancel: bool) -> ApiResult<()> {
    if sub.status != "active" {
        return Err(ApiError::bad("That subscription has already ended."));
    }
    if state.cfg.payments.provider == "stripe" {
        if let Some(r) = &sub.provider_ref {
            stripe::set_cancel_at_period_end(state, r, cancel).await?;
        }
    }
    sqlx::query("UPDATE billing_subscriptions SET cancel_at_period_end = ? WHERE id = ?")
        .bind(cancel)
        .bind(sub.id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Money went back to the buyer. Takes back what was bought where that makes sense.
pub async fn refunded(state: &AppState, payment_id: u64) -> ApiResult<()> {
    let done = sqlx::query("UPDATE payments SET status = 'refunded' WHERE id = ? AND status = 'paid'")
        .bind(payment_id)
        .execute(&state.db)
        .await?;
    if done.rows_affected() == 0 {
        return Ok(());
    }
    let Some(p) = load_payment(state, payment_id).await? else {
        return Ok(());
    };
    match p.kind.as_str() {
        "shop_item" if p.meta().get("gift_to").is_none() => {
            if let Some(item) = p.ref_id {
                crate::shop::revoke_item(state, p.user_id, item).await?;
            }
        }
        "listing" => crate::marketplace::on_refund(state, &p).await?,
        k if k.starts_with("creator_") => {
            crate::creator_hooks::on_refund(state, p.id, p.user_id, k, p.ref_id, p.amount_cents).await?;
        }
        _ => {}
    }
    Ok(())
}

// ---------- Phoenix Plus ----------

/// Does this person have Phoenix Plus right now?
pub async fn has_plus(state: &AppState, user_id: u64) -> ApiResult<bool> {
    let row: Option<(Option<DateTime<Utc>>,)> = sqlx::query_as("SELECT plus_until FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.and_then(|r| r.0).is_some_and(|t| t > Utc::now()))
}

/// Plus runs at least until `until`.
pub async fn extend_plus_to(state: &AppState, user_id: u64, until: DateTime<Utc>) -> ApiResult<()> {
    sqlx::query("UPDATE users SET plus_until = GREATEST(COALESCE(plus_until, ?), ?) WHERE id = ?")
        .bind(until)
        .bind(until)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    plus_started(state, user_id).await
}

/// Add months of Plus on top of whatever is left (gifts and staff grants).
pub async fn add_plus_months(state: &AppState, user_id: u64, months: u32) -> ApiResult<()> {
    let row: Option<(Option<DateTime<Utc>>,)> = sqlx::query_as("SELECT plus_until FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?;
    let from = row.and_then(|r| r.0).filter(|t| *t > Utc::now()).unwrap_or_else(Utc::now);
    let until = from.checked_add_months(Months::new(months)).unwrap_or(from);
    sqlx::query("UPDATE users SET plus_until = ? WHERE id = ?")
        .bind(until)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    plus_started(state, user_id).await
}

async fn plus_started(state: &AppState, user_id: u64) -> ApiResult<()> {
    grant_badge(state, user_id, "plus", None).await?;
    crate::flares::ensure_plus_slot(state, user_id).await?;
    Ok(())
}

/// Plus ran out: take the badge and the free Flare back.
async fn plus_ended(state: &AppState, user_id: u64) -> ApiResult<()> {
    sqlx::query("DELETE FROM badges WHERE user_id = ? AND badge = 'plus'")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    crate::flares::remove_plus_slot(state, user_id).await?;
    user_changed(state, user_id).await
}

pub async fn grant_badge(state: &AppState, user_id: u64, badge: &str, tier: Option<&str>) -> ApiResult<()> {
    let r = sqlx::query(
        "INSERT INTO badges (user_id, badge, tier) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE tier = VALUES(tier)",
    )
    .bind(user_id)
    .bind(badge)
    .bind(tier)
    .execute(&state.db)
    .await?;
    // MariaDB reports 0 rows when nothing changed.
    if r.rows_affected() > 0 {
        user_changed(state, user_id).await?;
    }
    Ok(())
}

/// Tell everyone who can see this person that their profile changed (badges, Plus, cosmetics).
pub async fn user_changed(state: &AppState, user_id: u64) -> ApiResult<()> {
    let me = models::load_me(&state.db, user_id).await?;
    let audience = models::presence_audience(&state.db, user_id).await?;
    state.gateway.dispatch(Target::Users(audience), "USER_UPDATE", &me.user);
    Ok(())
}

// ---------- Limits that Plus raises ----------

pub async fn message_length(state: &AppState, user_id: u64) -> usize {
    let base = state.cfg.limits.message_length;
    if enabled(state) && has_plus(state, user_id).await.unwrap_or(false) {
        base.max(state.cfg.payments.plus_message_length)
    } else {
        base
    }
}

pub async fn max_servers(state: &AppState, user_id: u64) -> i64 {
    let base = state.cfg.limits.max_servers_per_user;
    if enabled(state) && has_plus(state, user_id).await.unwrap_or(false) {
        base.max(state.cfg.payments.plus_max_servers)
    } else {
        base
    }
}

/// Upload limit in a channel, and whether a file over the normal limit should expire.
/// Returns (max MB, normal MB).
pub async fn upload_limit_mb(state: &AppState, user_id: u64, server_id: Option<u64>) -> (u64, u64) {
    let mut normal = state.cfg.storage.max_upload_mb;
    if !enabled(state) {
        return (normal, normal);
    }
    if let Some(sid) = server_id {
        normal = normal.max(crate::flares::perks_for(state, sid).await.upload_mb);
    }
    let max = if has_plus(state, user_id).await.unwrap_or(false) {
        normal.max(state.cfg.payments.plus_upload_mb)
    } else {
        normal
    };
    (max, normal)
}

/// The biggest request body the API must accept for uploads.
pub fn max_body_mb(cfg: &crate::config::Config) -> u64 {
    let mut m = cfg.storage.max_upload_mb;
    if cfg.payments.enabled {
        m = m.max(cfg.payments.plus_upload_mb).max(crate::flares::LEVELS[3].upload_mb);
    }
    m
}

// ---------- Background work ----------

/// Every few minutes: end subscriptions whose time ran out, renew test subscriptions, end Plus
/// that ran out, drop Flare Levels after their grace period, and grow Flare badges.
pub async fn billing_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(5 * 60));
    loop {
        tick.tick().await;
        if let Err(e) = sweep(&state).await {
            tracing::warn!("billing sweep: {e}");
        }
        if let Err(e) = crate::flares::sweep(&state).await {
            tracing::warn!("flare sweep: {e}");
        }
        if let Err(e) = crate::marketplace::sweep(&state).await {
            tracing::warn!("marketplace sweep: {e}");
        }
    }
}

pub async fn sweep(state: &AppState) -> ApiResult<()> {
    // Subscriptions past their period.
    let due: Vec<Subscription> = sqlx::query_as(&format!(
        "SELECT {SUB_COLS} FROM billing_subscriptions WHERE status = 'active' AND current_period_end < CURRENT_TIMESTAMP(3)"
    ))
    .fetch_all(&state.db)
    .await?;
    for sub in due {
        let test = sub.provider_ref.as_deref().is_some_and(|r| r.starts_with("test_"));
        if sub.cancel_at_period_end {
            end_subscription(state, &sub).await?;
        } else if test {
            // The test provider "charges" again on its own.
            let end = period_after(sub.current_period_end, &sub.interval);
            renew(state, &sub, end, None).await?;
        } else if sub.current_period_end + Duration::days(3) < Utc::now() {
            // Stripe retries failed renewals for a while; after 3 days with no payment, stop.
            end_subscription(state, &sub).await?;
        }
    }
    // Checkouts nobody finished.
    sqlx::query(
        "UPDATE payments SET status = 'expired' WHERE status = 'pending' AND created_at < CURRENT_TIMESTAMP(3) - INTERVAL 1 DAY",
    )
    .execute(&state.db)
    .await?;
    // Plus that ran out.
    let lapsed: Vec<(u64,)> = sqlx::query_as(
        "SELECT u.id FROM users u JOIN badges b ON b.user_id = u.id AND b.badge = 'plus' \
         WHERE u.plus_until IS NULL OR u.plus_until < CURRENT_TIMESTAMP(3)",
    )
    .fetch_all(&state.db)
    .await?;
    for (uid,) in lapsed {
        plus_ended(state, uid).await?;
    }
    Ok(())
}

/// Format cents for people, e.g. 299 -> "$2.99".
pub fn money(cents: i64, currency: &str) -> String {
    let sym = match currency {
        "usd" | "cad" | "aud" | "nzd" => "$",
        "eur" => "€",
        "gbp" => "£",
        "jpy" => "¥",
        _ => "",
    };
    let s = format!("{sym}{}.{:02}", cents / 100, cents % 100);
    if sym.is_empty() {
        format!("{s} {}", currency.to_uppercase())
    } else {
        s
    }
}

/// Split a sale: (platform fee, seller's share).
pub fn split(cut_percent: u32, gross: u32) -> (u32, u32) {
    let pct = cut_percent.min(100);
    let fee = (gross as u64 * pct as u64).div_ceil(100) as u32;
    (fee, gross - fee)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_formats() {
        assert_eq!(money(299, "usd"), "$2.99");
        assert_eq!(money(2999, "eur"), "€29.99");
        assert_eq!(money(5, "chf"), "0.05 CHF");
    }

    #[test]
    fn cut() {
        assert_eq!(split(15, 1000), (150, 850));
        assert_eq!(split(15, 199), (30, 169));
        assert_eq!(split(0, 500), (0, 500));
    }

    #[test]
    fn periods() {
        let t = DateTime::parse_from_rfc3339("2026-01-31T00:00:00Z").unwrap().with_timezone(&Utc);
        assert_eq!(period_after(t, "month").to_rfc3339(), "2026-02-28T00:00:00+00:00");
        assert_eq!(period_after(t, "year").to_rfc3339(), "2027-01-31T00:00:00+00:00");
    }
}
