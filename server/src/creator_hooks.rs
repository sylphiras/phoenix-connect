//! Where the payments layer hands creator purchases (kinds starting with `creator_`) to the
//! Phase 6 creator tools: server subscription tiers and tips (see `crate::creator`).

use crate::error::ApiResult;
use crate::state::AppState;

/// Money for a creator purchase (or a renewal of one) arrived.
pub async fn on_paid(
    state: &AppState,
    payment_id: u64,
    buyer_id: u64,
    kind: &str,
    ref_id: Option<u64>,
    gross_cents: u32,
) -> ApiResult<()> {
    crate::creator::on_paid(state, payment_id, buyer_id, kind, ref_id, gross_cents).await
}

/// A recurring creator purchase stopped.
pub async fn on_subscription_ended(
    state: &AppState,
    buyer_id: u64,
    kind: &str,
    ref_id: Option<u64>,
) -> ApiResult<()> {
    crate::creator::on_subscription_ended(state, buyer_id, kind, ref_id).await
}

/// A creator purchase was fully refunded.
pub async fn on_refund(
    state: &AppState,
    payment_id: u64,
    buyer_id: u64,
    kind: &str,
    ref_id: Option<u64>,
    _gross_cents: u32,
) -> ApiResult<()> {
    crate::creator::on_refund(state, buyer_id, kind, ref_id).await?;
    crate::marketplace::record_refund(state, payment_id).await
}
