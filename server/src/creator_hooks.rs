//! Where the payments layer hands creator purchases (kinds starting with `creator_`) to the
//! creator tools: server subscription tiers, tips, and content drops. The creator tools replace
//! these bodies with calls into their own sales ledger (`record_sale`).

use crate::error::ApiResult;
use crate::state::AppState;

/// Money for a creator purchase (or a renewal of one) arrived.
pub async fn on_paid(
    _state: &AppState,
    payment_id: u64,
    buyer_id: u64,
    kind: &str,
    ref_id: Option<u64>,
    gross_cents: u32,
) -> ApiResult<()> {
    tracing::info!("creator payment {payment_id}: {kind} {ref_id:?} by {buyer_id} for {gross_cents} (no creator tools yet)");
    Ok(())
}

/// A recurring creator purchase stopped.
pub async fn on_subscription_ended(
    _state: &AppState,
    _buyer_id: u64,
    _kind: &str,
    _ref_id: Option<u64>,
) -> ApiResult<()> {
    Ok(())
}

/// A creator purchase was fully refunded.
pub async fn on_refund(
    _state: &AppState,
    _payment_id: u64,
    _buyer_id: u64,
    _kind: &str,
    _ref_id: Option<u64>,
    _gross_cents: u32,
) -> ApiResult<()> {
    Ok(())
}
