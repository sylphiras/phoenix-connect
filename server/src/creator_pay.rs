//! Temporary stand-in for the payments layer (`crate::payments` and `crate::marketplace`, built in
//! the Phase 8 revenue work), with the same function shapes so the creator tools can switch to the
//! real calls in one small change once both are on main.
//!
//! Until then no real money moves: checkout is refused unless `PHOENIX_TEST_PAYMENTS=1` is set,
//! which completes purchases on the spot for development and tests.

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use serde::Serialize;
use serde_json::Value;

pub struct Purchase {
    /// creator_tier or creator_tip
    pub kind: String,
    pub ref_id: Option<u64>,
    pub quantity: u32,
    pub unit_cents: u32,
    /// "month" for subscriptions.
    pub interval: Option<&'static str>,
    pub title: String,
    pub metadata: Value,
}

#[derive(Serialize)]
pub struct Checkout {
    #[serde(with = "crate::ids::as_string")]
    pub payment_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub completed: bool,
}

fn test_mode() -> bool {
    std::env::var("PHOENIX_TEST_PAYMENTS").is_ok_and(|v| v == "1")
}

/// Start paying for something.
pub async fn checkout(state: &AppState, user_id: u64, p: Purchase) -> ApiResult<Checkout> {
    if !test_mode() {
        return Err(ApiError::bad(
            "Payments aren't set up on this Phoenix server yet, so nothing can be bought.",
        ));
    }
    let total = p.unit_cents.saturating_mul(p.quantity.max(1));
    if total < 50 {
        return Err(ApiError::bad("That's below the smallest amount that can be charged."));
    }
    let payment_id = state.id();
    tracing::info!("test payment {payment_id}: {} ({}) {total} cents, interval {:?}, {}", p.kind, p.title, p.interval, p.metadata);
    crate::creator::on_paid(state, payment_id, user_id, &p.kind, p.ref_id, total).await?;
    Ok(Checkout { payment_id, url: None, completed: true })
}

/// Stop a recurring purchase at the end of the period it's paid for.
pub async fn cancel_recurring(state: &AppState, user_id: u64, kind: &str, ref_id: u64) -> ApiResult<()> {
    // With the real processor this cancels the subscription there; the processor then reports
    // the end through creator::on_subscription_ended. In test mode there is nothing to cancel.
    let _ = (state, user_id, kind, ref_id);
    Ok(())
}

/// Credit a sale to the seller (85% after the 15% platform cut, in the shared seller ledger).
pub async fn record_sale(
    _state: &AppState,
    payment_id: u64,
    seller_id: u64,
    server_id: Option<u64>,
    description: &str,
    gross_cents: u32,
) -> ApiResult<()> {
    tracing::info!("test sale {payment_id}: {gross_cents} cents to {seller_id} (server {server_id:?}): {description}");
    Ok(())
}
