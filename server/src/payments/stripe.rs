//! Stripe, over its plain HTTPS API (no SDK): hosted Checkout for purchases and subscriptions,
//! webhooks for "the money arrived", and Connect Express accounts for paying sellers.

use super::Purchase;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use chrono::{DateTime, TimeZone, Utc};
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;

const API: &str = "https://api.stripe.com/v1";

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

async fn post(state: &AppState, path: &str, form: &[(String, String)], idempotency: Option<&str>) -> ApiResult<Value> {
    let mut req = client()
        .post(format!("{API}{path}"))
        .basic_auth(&state.cfg.payments.stripe_secret_key, Some(""))
        .form(form);
    if let Some(k) = idempotency {
        req = req.header("Idempotency-Key", k);
    }
    let res = req.send().await.map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    let status = res.status();
    let bytes = res.bytes().await.map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    if !status.is_success() {
        let msg = body["error"]["message"].as_str().unwrap_or("unknown error");
        tracing::warn!("Stripe {path} -> {status}: {msg}");
        return Err(ApiError::Internal(anyhow::anyhow!("Stripe said: {msg}")));
    }
    Ok(body)
}

fn kv(k: &str, v: impl ToString) -> (String, String) {
    (k.to_owned(), v.to_string())
}

/// Create a hosted Checkout page. Returns (session id, URL).
pub async fn create_checkout(state: &AppState, payment_id: u64, p: &Purchase, email: &str) -> ApiResult<(String, String)> {
    let base = state.cfg.server.public_url.trim_end_matches('/');
    let mut f = vec![
        kv("mode", if p.interval.is_some() { "subscription" } else { "payment" }),
        kv("success_url", format!("{base}/app?billing=done&payment={payment_id}")),
        kv("cancel_url", format!("{base}/app?billing=cancelled&payment={payment_id}")),
        kv("customer_email", email),
        kv("client_reference_id", payment_id),
        kv("metadata[payment_id]", payment_id),
        kv("line_items[0][quantity]", p.quantity.max(1)),
        kv("line_items[0][price_data][currency]", &state.cfg.payments.currency),
        kv("line_items[0][price_data][unit_amount]", p.unit_cents),
        kv("line_items[0][price_data][product_data][name]", &p.title),
    ];
    match p.interval {
        Some(i) => {
            f.push(kv("line_items[0][price_data][recurring][interval]", i));
            f.push(kv("subscription_data[metadata][payment_id]", payment_id));
        }
        None => f.push(kv("payment_intent_data[metadata][payment_id]", payment_id)),
    }
    let s = post(state, "/checkout/sessions", &f, Some(&format!("checkout-{payment_id}"))).await?;
    let id = s["id"].as_str().unwrap_or_default().to_owned();
    let url = s["url"].as_str().unwrap_or_default().to_owned();
    if id.is_empty() || url.is_empty() {
        return Err(ApiError::Internal(anyhow::anyhow!("Stripe returned no checkout URL")));
    }
    Ok((id, url))
}

pub async fn set_cancel_at_period_end(state: &AppState, sub: &str, cancel: bool) -> ApiResult<()> {
    post(state, &format!("/subscriptions/{sub}"), &[kv("cancel_at_period_end", cancel)], None).await?;
    Ok(())
}

/// Refund a one-time payment in full. Stripe then sends charge.refunded, which takes things back.
pub async fn refund(state: &AppState, charge: &str) -> ApiResult<()> {
    if !charge.starts_with("pi_") {
        return Err(ApiError::bad("Refund subscription renewals from the Stripe dashboard."));
    }
    post(state, "/refunds", &[kv("payment_intent", charge)], Some(&format!("refund-{charge}"))).await?;
    Ok(())
}

// ---------- Connect (paying sellers) ----------

/// Create an Express account for a seller. Returns its id (acct_...).
pub async fn create_account(state: &AppState, email: &str) -> ApiResult<String> {
    let a = post(
        state,
        "/accounts",
        &[
            // An Express account, described with controller properties (Stripe's current way).
            kv("controller[stripe_dashboard][type]", "express"),
            kv("controller[fees][payer]", "application"),
            kv("controller[losses][payments]", "application"),
            kv("controller[requirement_collection]", "stripe"),
            kv("email", email),
            kv("capabilities[transfers][requested]", true),
        ],
        None,
    )
    .await?;
    a["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("Stripe returned no account id")))
}

/// A one-time link where the seller fills in their bank and identity details with Stripe.
pub async fn onboarding_link(state: &AppState, account: &str) -> ApiResult<String> {
    let base = state.cfg.server.public_url.trim_end_matches('/');
    let l = post(
        state,
        "/account_links",
        &[
            kv("account", account),
            kv("type", "account_onboarding"),
            kv("refresh_url", format!("{base}/app?payouts=retry")),
            kv("return_url", format!("{base}/app?payouts=done")),
        ],
        None,
    )
    .await?;
    l["url"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("Stripe returned no onboarding link")))
}

/// Can this account receive payouts yet?
pub async fn account_ready(state: &AppState, account: &str) -> ApiResult<bool> {
    let res = client()
        .get(format!("{API}/accounts/{account}"))
        .basic_auth(&state.cfg.payments.stripe_secret_key, Some(""))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    let bytes = res.bytes().await.map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    let a: Value = serde_json::from_slice(&bytes).map_err(|e| anyhow::anyhow!("Stripe: {e}"))?;
    Ok(a["payouts_enabled"].as_bool().unwrap_or(false))
}

/// Send money from the platform's balance to a seller. `key` makes retries safe.
pub async fn transfer(state: &AppState, account: &str, cents: u32, what: &str, key: &str) -> ApiResult<String> {
    let t = post(
        state,
        "/transfers",
        &[
            kv("amount", cents),
            kv("currency", &state.cfg.payments.currency),
            kv("destination", account),
            kv("description", what),
        ],
        Some(key),
    )
    .await?;
    Ok(t["id"].as_str().unwrap_or_default().to_owned())
}

// ---------- Webhooks ----------

/// Check the `Stripe-Signature` header: HMAC-SHA256 of "{t}.{body}", at most 5 minutes old.
pub fn verify_signature(secret: &str, header: &str, body: &[u8], now: i64) -> bool {
    let mut t = None;
    let mut sigs = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => t = v.parse::<i64>().ok(),
            Some(("v1", v)) => sigs.push(v.to_owned()),
            _ => {}
        }
    }
    let Some(t) = t else { return false };
    if (now - t).abs() > 300 {
        return false;
    }
    sigs.iter().any(|s| {
        let Ok(expected) = hex::decode(s) else { return false };
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else { return false };
        mac.update(t.to_string().as_bytes());
        mac.update(b".");
        mac.update(body);
        mac.verify_slice(&expected).is_ok()
    })
}

fn ts(v: &Value) -> Option<DateTime<Utc>> {
    v.as_i64().and_then(|t| Utc.timestamp_opt(t, 0).single())
}

fn str_of(v: &Value) -> Option<String> {
    // Expandable fields are either an id or an object with an id.
    v.as_str().map(str::to_owned).or_else(|| v["id"].as_str().map(str::to_owned))
}

/// Handle one verified webhook event.
pub async fn handle_event(state: &AppState, event: &Value) -> ApiResult<()> {
    let kind = event["type"].as_str().unwrap_or_default();
    let obj = &event["data"]["object"];
    match kind {
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" => {
            let paid = matches!(obj["payment_status"].as_str(), Some("paid" | "no_payment_required"));
            let Some(pid) = obj["metadata"]["payment_id"].as_str().and_then(|s| s.parse::<u64>().ok()) else {
                return Ok(());
            };
            if paid {
                let charge = str_of(&obj["payment_intent"]).or_else(|| str_of(&obj["invoice"]));
                super::mark_paid(state, pid, str_of(&obj["subscription"]), charge, None).await?;
            }
        }
        "checkout.session.async_payment_failed" | "checkout.session.expired" => {
            if let Some(pid) = obj["metadata"]["payment_id"].as_str().and_then(|s| s.parse::<u64>().ok()) {
                sqlx::query("UPDATE payments SET status = 'failed' WHERE id = ? AND status = 'pending'")
                    .bind(pid)
                    .execute(&state.db)
                    .await?;
            }
        }
        "invoice.paid" => {
            // The first invoice is handled by checkout.session.completed; this is for renewals.
            if obj["billing_reason"].as_str() != Some("subscription_cycle") {
                return Ok(());
            }
            let sub_ref = str_of(&obj["subscription"])
                .or_else(|| str_of(&obj["parent"]["subscription_details"]["subscription"]));
            let Some(sub_ref) = sub_ref else { return Ok(()) };
            let Some(sub) = super::subscription_by_ref(state, &sub_ref).await? else {
                return Ok(());
            };
            let end = ts(&obj["lines"]["data"][0]["period"]["end"]).unwrap_or(sub.current_period_end);
            super::renew(state, &sub, end, str_of(&obj["id"])).await?;
        }
        "customer.subscription.updated" => {
            if let Some(sub) = super::subscription_by_ref(state, obj["id"].as_str().unwrap_or_default()).await? {
                let cancel = obj["cancel_at_period_end"].as_bool().unwrap_or(false);
                sqlx::query("UPDATE billing_subscriptions SET cancel_at_period_end = ? WHERE id = ?")
                    .bind(cancel)
                    .bind(sub.id)
                    .execute(&state.db)
                    .await?;
            }
        }
        "customer.subscription.deleted" => {
            if let Some(sub) = super::subscription_by_ref(state, obj["id"].as_str().unwrap_or_default()).await? {
                super::end_subscription(state, &sub).await?;
            }
        }
        "charge.refunded" => {
            // Only a full refund takes things back.
            if obj["refunded"].as_bool() != Some(true) {
                return Ok(());
            }
            for r in [str_of(&obj["payment_intent"]), str_of(&obj["invoice"])].into_iter().flatten() {
                let row: Option<(u64,)> = sqlx::query_as("SELECT id FROM payments WHERE provider_charge = ?")
                    .bind(&r)
                    .fetch_optional(&state.db)
                    .await?;
                if let Some((pid,)) = row {
                    super::refunded(state, pid).await?;
                }
            }
        }
        "account.updated" => {
            let ready = obj["payouts_enabled"].as_bool().unwrap_or(false);
            sqlx::query("UPDATE payout_accounts SET ready = ? WHERE account_id = ?")
                .bind(ready)
                .bind(obj["id"].as_str().unwrap_or_default())
                .execute(&state.db)
                .await?;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::verify_signature;
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    #[test]
    fn signatures() {
        let body = br#"{"id":"evt_1"}"#;
        let mut mac = Hmac::<Sha256>::new_from_slice(b"whsec_test").unwrap();
        mac.update(b"1000.");
        mac.update(body);
        let sig = hex::encode(mac.finalize().into_bytes());
        let header = format!("t=1000,v1=deadbeef,v1={sig}");
        assert!(verify_signature("whsec_test", &header, body, 1100));
        assert!(!verify_signature("whsec_test", &header, body, 2000), "too old");
        assert!(!verify_signature("whsec_other", &header, body, 1100), "wrong secret");
        assert!(!verify_signature("whsec_test", &header, b"{}", 1100), "changed body");
    }
}
