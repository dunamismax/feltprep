//! Stripe hosted subscription billing routes (`P2.6`, `D-14`, `Q-6`):
//! - `POST /api/v1/billing/checkout`
//! - `POST /api/v1/billing/portal`
//! - `POST /api/v1/billing/webhook`
//!
//! Active strictly when `FELTPREP_MODE=hosted`; in `selfhost` mode every route returns
//! `404 not_found` so self-hosters have zero subscription wall or billing surface.
//!
//! Webhook payloads are verified on raw request bytes via `Stripe-Signature` HMAC-SHA256
//! with replay-window enforcement before JSON parsing, and persisted atomically alongside
//! `stripe_webhook_events` for strict idempotency.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::{ct_eq, OptionalSession};
use crate::config::{Mode, StripeConfig};
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

fn no_store_json<T: Serialize>(status: StatusCode, value: &T) -> Response {
    let mut resp = (status, Json(value)).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn require_hosted_stripe(state: &AppState) -> ApiResult<&StripeConfig> {
    let cfg = state.config();
    if cfg.mode != Mode::Hosted {
        return Err(ApiError::not_found("billing"));
    }
    if cfg.candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    cfg.stripe.as_ref().ok_or_else(|| {
        ApiError::unavailable("billing_not_configured", "Stripe billing is not configured on this server yet")
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutRequest {
    #[serde(default = "default_interval")]
    pub interval: String,
}

fn default_interval() -> String {
    "monthly".to_string()
}

#[derive(Serialize)]
pub struct CheckoutResponse {
    pub url: String,
    pub session_id: String,
}

#[derive(Serialize)]
pub struct PortalResponse {
    pub url: String,
}

#[derive(Deserialize)]
struct StripeCustomerResp {
    id: String,
}

#[derive(Deserialize)]
struct StripeSessionResp {
    id: String,
    url: Option<String>,
}

#[derive(Deserialize)]
struct StripePortalResp {
    url: String,
}

/// `POST /api/v1/billing/checkout`: authenticated hosted user creates/reuses a Stripe Customer
/// and receives a hosted Stripe Checkout session URL for the chosen billing interval.
pub async fn checkout(
    State(state): State<AppState>,
    OptionalSession(sess): OptionalSession,
    ApiJson(req): ApiJson<CheckoutRequest>,
) -> ApiResult<Response> {
    let stripe = require_hosted_stripe(&state)?;
    let Some(sess) = sess else {
        return Err(ApiError::unauthenticated());
    };
    if sess.is_owner {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "already_entitled",
            "Super-admin accounts already have full access without a subscription",
        ));
    }

    let interval = req.interval.trim().to_ascii_lowercase();
    let price_id = stripe
        .price_for_interval(&interval)
        .ok_or_else(|| ApiError::invalid_config("billing interval must be a configured `monthly` or `annual` plan"))?;

    let existing: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT stripe_customer_id, status FROM subscriptions WHERE user_id = $1")
            .bind(sess.user.id)
            .fetch_optional(state.db())
            .await
            .map_err(ApiError::db)?;

    if let Some((Some(_), ref status)) = existing {
        if matches!(status.as_str(), "active" | "trialing") {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "already_subscribed",
                "you already have an active subscription; open Manage Billing to change plans or update payment details",
            ));
        }
    }

    let customer_id = match existing.and_then(|(cid, _)| cid) {
        Some(cid) => cid,
        None => {
            let created =
                create_stripe_customer(state.http(), stripe, sess.user.id, &sess.user.email, &sess.user.display_name)
                    .await?;
            sqlx::query(
                "INSERT INTO subscriptions (user_id, stripe_customer_id, status, updated_at) \
                 VALUES ($1, $2, 'none', now()) \
                 ON CONFLICT (user_id) DO UPDATE SET \
                     stripe_customer_id = COALESCE(subscriptions.stripe_customer_id, EXCLUDED.stripe_customer_id), \
                     updated_at = now()",
            )
            .bind(sess.user.id)
            .bind(&created)
            .execute(state.db())
            .await
            .map_err(ApiError::db)?;
            created
        }
    };

    let public_url = &state.config().public_url;
    let success_url = format!("{public_url}/pricing?checkout=success");
    let cancel_url = format!("{public_url}/pricing?checkout=cancel");
    let uid_str = sess.user.id.to_string();

    let resp = state
        .http()
        .post(format!("{}/v1/checkout/sessions", stripe.api_base))
        .bearer_auth(&stripe.secret_key)
        .form(&[
            ("mode", "subscription"),
            ("customer", customer_id.as_str()),
            ("line_items[0][price]", price_id),
            ("line_items[0][quantity]", "1"),
            ("client_reference_id", uid_str.as_str()),
            ("metadata[user_id]", uid_str.as_str()),
            ("subscription_data[metadata][user_id]", uid_str.as_str()),
            ("allow_promotion_codes", "true"),
            ("success_url", success_url.as_str()),
            ("cancel_url", cancel_url.as_str()),
        ])
        .send()
        .await
        .map_err(|e| ApiError::internal("stripe checkout session request", e))?;

    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "stripe checkout session creation rejected");
        return Err(ApiError::unavailable("stripe_error", "could not start Stripe checkout; try again shortly"));
    }

    let body: StripeSessionResp =
        resp.json().await.map_err(|e| ApiError::internal("parse stripe checkout session", e))?;
    let url = body.url.ok_or_else(|| {
        ApiError::unavailable("stripe_error", "Stripe checkout session did not include a redirect URL")
    })?;

    Ok(no_store_json(StatusCode::OK, &CheckoutResponse { url, session_id: body.id }))
}

async fn create_stripe_customer(
    http: &reqwest::Client,
    stripe: &StripeConfig,
    user_id: Uuid,
    email: &str,
    display_name: &str,
) -> ApiResult<String> {
    let uid_str = user_id.to_string();
    let mut form = vec![("email", email), ("metadata[user_id]", uid_str.as_str())];
    if !display_name.trim().is_empty() {
        form.push(("name", display_name.trim()));
    }
    let resp = http
        .post(format!("{}/v1/customers", stripe.api_base))
        .bearer_auth(&stripe.secret_key)
        .header("Idempotency-Key", format!("feltprep-customer-{user_id}"))
        .form(&form)
        .send()
        .await
        .map_err(|e| ApiError::internal("stripe customer request", e))?;

    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "stripe customer creation rejected");
        return Err(ApiError::unavailable("stripe_error", "could not initialize Stripe customer profile"));
    }
    let body: StripeCustomerResp =
        resp.json().await.map_err(|e| ApiError::internal("parse stripe customer response", e))?;
    Ok(body.id)
}

/// `POST /api/v1/billing/portal`: authenticated subscriber opens Stripe Customer Portal
/// to manage payment methods, switch billing interval, or cancel.
pub async fn portal(State(state): State<AppState>, OptionalSession(sess): OptionalSession) -> ApiResult<Response> {
    let stripe = require_hosted_stripe(&state)?;
    let Some(sess) = sess else {
        return Err(ApiError::unauthenticated());
    };

    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT stripe_customer_id FROM subscriptions WHERE user_id = $1")
            .bind(sess.user.id)
            .fetch_optional(state.db())
            .await
            .map_err(ApiError::db)?;

    let Some(customer_id) = row.and_then(|(c,)| c) else {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "no_billing_account",
            "no Stripe billing profile is linked to this account yet",
        ));
    };

    let return_url = format!("{}/pricing?portal=return", state.config().public_url);
    let resp = state
        .http()
        .post(format!("{}/v1/billing_portal/sessions", stripe.api_base))
        .bearer_auth(&stripe.secret_key)
        .form(&[("customer", customer_id.as_str()), ("return_url", return_url.as_str())])
        .send()
        .await
        .map_err(|e| ApiError::internal("stripe portal session request", e))?;

    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "stripe portal session creation rejected");
        return Err(ApiError::unavailable("stripe_error", "could not open Stripe billing portal; try again shortly"));
    }

    let body: StripePortalResp =
        resp.json().await.map_err(|e| ApiError::internal("parse stripe portal response", e))?;
    Ok(no_store_json(StatusCode::OK, &PortalResponse { url: body.url }))
}

/// Verifies a `Stripe-Signature` header (`t=<ts>,v1=<hex>[,v1=...]`) against raw request bytes
/// with HMAC-SHA256, constant-time comparison, and replay-window tolerance.
pub fn verify_stripe_signature(
    header_val: &str,
    secret: &str,
    payload: &[u8],
    now_ts: i64,
    tolerance_secs: i64,
) -> Result<i64, &'static str> {
    let mut timestamp: Option<i64> = None;
    let mut v1_sigs: Vec<[u8; 32]> = Vec::new();

    for part in header_val.split(',') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        match k.trim() {
            "t" => {
                if let Ok(ts) = v.trim().parse::<i64>() {
                    timestamp = Some(ts);
                } else {
                    return Err("invalid timestamp in Stripe-Signature");
                }
            }
            "v1" => {
                if let Some(bytes) = decode_hex_32(v.trim()) {
                    v1_sigs.push(bytes);
                }
            }
            _ => {}
        }
    }

    let Some(ts) = timestamp else {
        return Err("missing timestamp in Stripe-Signature");
    };
    if v1_sigs.is_empty() {
        return Err("missing v1 signature in Stripe-Signature");
    }
    if (now_ts - ts).abs() > tolerance_secs {
        return Err("Stripe-Signature timestamp outside replay tolerance");
    }

    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).map_err(|_| "invalid webhook secret")?;
    mac.update(ts.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();

    if v1_sigs.iter().any(|sig| ct_eq(expected.as_slice(), sig)) {
        Ok(ts)
    } else {
        Err("Stripe-Signature verification failed")
    }
}

/// Computes a `Stripe-Signature` header value (`t=<ts>,v1=<hex>`) for tests and verification.
pub fn sign_stripe_payload(secret: &str, timestamp: i64, payload: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let digest = mac.finalize().into_bytes();
    format!("t={timestamp},v1={}", encode_hex(&digest))
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = hex_nibble(bytes[2 * i])?;
        let lo = hex_nibble(bytes[2 * i + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Maps Stripe subscription status strings into FeltPrep's strict 5-state domain.
pub fn map_stripe_status(stripe_status: &str) -> &'static str {
    match stripe_status {
        "active" => "active",
        "trialing" => "trialing",
        "past_due" | "unpaid" | "incomplete" => "past_due",
        "canceled" | "incomplete_expired" | "paused" => "canceled",
        _ => "none",
    }
}

#[derive(Deserialize)]
struct StripeEvent {
    id: String,
    #[serde(rename = "type")]
    event_type: String,
    data: StripeEventData,
}

#[derive(Deserialize)]
struct StripeEventData {
    object: Value,
}

/// `POST /api/v1/billing/webhook`: verifies `Stripe-Signature` HMAC-SHA256 on raw body bytes
/// and atomically updates PostgreSQL `subscriptions` with strict event-ID deduplication.
pub async fn webhook(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Response> {
    let stripe = require_hosted_stripe(&state)?;

    let sig_header = headers.get("stripe-signature").and_then(|v| v.to_str().ok()).ok_or_else(|| {
        ApiError::new(StatusCode::BAD_REQUEST, "invalid_signature", "missing Stripe-Signature header")
    })?;

    verify_stripe_signature(
        sig_header,
        &stripe.webhook_secret,
        &body,
        Utc::now().timestamp(),
        stripe.webhook_tolerance_secs,
    )
    .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, "invalid_signature", reason))?;

    let event: StripeEvent =
        serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("malformed Stripe webhook JSON payload"))?;

    if event.id.trim().is_empty() || event.event_type.trim().is_empty() {
        return Err(ApiError::bad_request("Stripe webhook event missing id or type"));
    }

    let mut tx = state.db().begin().await.map_err(ApiError::db)?;

    let inserted: Option<(String,)> = sqlx::query_as(
        "INSERT INTO stripe_webhook_events (event_id, event_type) \
         VALUES ($1, $2) \
         ON CONFLICT (event_id) DO NOTHING \
         RETURNING event_id",
    )
    .bind(event.id.trim())
    .bind(event.event_type.trim())
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::db)?;

    if inserted.is_none() {
        tx.commit().await.map_err(ApiError::db)?;
        return Ok(no_store_json(StatusCode::OK, &json!({ "received": true, "duplicate": true })));
    }

    let handled = match event.event_type.as_str() {
        "checkout.session.completed" => handle_checkout_completed(&mut tx, &event.data.object).await?,
        "customer.subscription.created" | "customer.subscription.updated" => {
            handle_subscription_upsert(&mut tx, &event.data.object, None).await?
        }
        "customer.subscription.deleted" => {
            handle_subscription_upsert(&mut tx, &event.data.object, Some("canceled")).await?
        }
        "invoice.payment_failed" => handle_invoice_payment_failed(&mut tx, &event.data.object).await?,
        _ => false,
    };

    tx.commit().await.map_err(ApiError::db)?;
    Ok(no_store_json(StatusCode::OK, &json!({ "received": true, "duplicate": false, "handled": handled })))
}

fn str_field<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn nested_str<'a>(obj: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = obj;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn parse_uuid_opt(s: Option<&str>) -> Option<Uuid> {
    s.and_then(|v| Uuid::parse_str(v).ok())
}

fn parse_unix_ts(obj: &Value) -> Option<DateTime<Utc>> {
    let raw = obj
        .get("current_period_end")
        .and_then(Value::as_i64)
        .or_else(|| obj.pointer("/items/data/0/current_period_end").and_then(Value::as_i64))?;
    DateTime::from_timestamp(raw, 0)
}

/// Whether a live subscription is scheduled to end, and when access ends.
///
/// Stripe signals a scheduled cancellation two ways: the legacy `cancel_at_period_end: true`,
/// or a `cancel_at` timestamp. Flexible billing mode (and every Customer Portal cancellation
/// on current API versions) sets `cancel_at` to the period end while leaving
/// `cancel_at_period_end` false, so both must be read. When `cancel_at` falls before the
/// period end (a Dashboard cancellation on a custom date), that earlier date is when access
/// ends. Display only: entitlement follows `status`, and the real end arrives as
/// `customer.subscription.deleted`.
pub fn scheduled_cancellation(obj: &Value, status: &str) -> (bool, Option<DateTime<Utc>>) {
    let period_end = parse_unix_ts(obj);
    if status == "canceled" {
        return (false, period_end);
    }
    let cancel_at = obj.get("cancel_at").and_then(Value::as_i64).and_then(|ts| DateTime::from_timestamp(ts, 0));
    let flagged = obj.get("cancel_at_period_end").and_then(Value::as_bool).unwrap_or(false);
    let ends = match (period_end, cancel_at) {
        (Some(p), Some(c)) => Some(p.min(c)),
        (p, c) => p.or(c),
    };
    (flagged || cancel_at.is_some(), ends)
}

async fn resolve_user_id(
    tx: &mut Transaction<'_, Postgres>,
    explicit_uid: Option<Uuid>,
    sub_id: Option<&str>,
    customer_id: Option<&str>,
) -> ApiResult<Option<Uuid>> {
    if let Some(uid) = explicit_uid {
        let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1")
            .bind(uid)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::db)?;
        if exists.is_some() {
            return Ok(Some(uid));
        }
    }
    if let Some(sid) = sub_id {
        let found: Option<(Uuid,)> =
            sqlx::query_as("SELECT user_id FROM subscriptions WHERE stripe_subscription_id = $1")
                .bind(sid)
                .fetch_optional(&mut **tx)
                .await
                .map_err(ApiError::db)?;
        if let Some((uid,)) = found {
            return Ok(Some(uid));
        }
    }
    if let Some(cid) = customer_id {
        let found: Option<(Uuid,)> = sqlx::query_as("SELECT user_id FROM subscriptions WHERE stripe_customer_id = $1")
            .bind(cid)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::db)?;
        if let Some((uid,)) = found {
            return Ok(Some(uid));
        }
    }
    Ok(None)
}

async fn handle_checkout_completed(tx: &mut Transaction<'_, Postgres>, obj: &Value) -> ApiResult<bool> {
    let customer_id = str_field(obj, "customer");
    let sub_id = str_field(obj, "subscription");
    let explicit_uid = parse_uuid_opt(str_field(obj, "client_reference_id"))
        .or_else(|| parse_uuid_opt(nested_str(obj, &["metadata", "user_id"])));

    let Some(user_id) = resolve_user_id(tx, explicit_uid, sub_id, customer_id).await? else {
        tracing::warn!("checkout.session.completed could not match a FeltPrep user");
        return Ok(false);
    };

    let payment_status = str_field(obj, "payment_status").unwrap_or("");
    let promote_active = matches!(payment_status, "paid" | "no_payment_required");
    let new_status = if promote_active { "active" } else { "none" };

    sqlx::query(
        "INSERT INTO subscriptions (user_id, stripe_customer_id, stripe_subscription_id, status, updated_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (user_id) DO UPDATE SET \
             stripe_customer_id = COALESCE(EXCLUDED.stripe_customer_id, subscriptions.stripe_customer_id), \
             stripe_subscription_id = COALESCE(EXCLUDED.stripe_subscription_id, subscriptions.stripe_subscription_id), \
             status = CASE \
                 WHEN $5 AND subscriptions.status IN ('none', 'canceled', 'past_due') THEN 'active' \
                 ELSE subscriptions.status \
             END, \
             cancel_at_period_end = CASE WHEN $5 THEN false ELSE subscriptions.cancel_at_period_end END, \
             updated_at = now()",
    )
    .bind(user_id)
    .bind(customer_id)
    .bind(sub_id)
    .bind(new_status)
    .bind(promote_active)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::db)?;

    Ok(true)
}

async fn handle_subscription_upsert(
    tx: &mut Transaction<'_, Postgres>,
    obj: &Value,
    forced_status: Option<&'static str>,
) -> ApiResult<bool> {
    let sub_id = str_field(obj, "id");
    let customer_id = str_field(obj, "customer");
    let explicit_uid = parse_uuid_opt(nested_str(obj, &["metadata", "user_id"]));
    let price_id =
        obj.pointer("/items/data/0/price/id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let status = forced_status.unwrap_or_else(|| map_stripe_status(str_field(obj, "status").unwrap_or("none")));
    let (cancel_at_period_end, period_end) = scheduled_cancellation(obj, status);

    let Some(user_id) = resolve_user_id(tx, explicit_uid, sub_id, customer_id).await? else {
        tracing::warn!("stripe subscription event could not match a FeltPrep user");
        return Ok(false);
    };

    sqlx::query(
        "INSERT INTO subscriptions \
             (user_id, stripe_customer_id, stripe_subscription_id, stripe_price_id, status, current_period_end, cancel_at_period_end, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
         ON CONFLICT (user_id) DO UPDATE SET \
             stripe_customer_id = COALESCE(EXCLUDED.stripe_customer_id, subscriptions.stripe_customer_id), \
             stripe_subscription_id = COALESCE(EXCLUDED.stripe_subscription_id, subscriptions.stripe_subscription_id), \
             stripe_price_id = COALESCE(EXCLUDED.stripe_price_id, subscriptions.stripe_price_id), \
             status = EXCLUDED.status, \
             current_period_end = COALESCE(EXCLUDED.current_period_end, subscriptions.current_period_end), \
             cancel_at_period_end = EXCLUDED.cancel_at_period_end, \
             updated_at = now()",
    )
    .bind(user_id)
    .bind(customer_id)
    .bind(sub_id)
    .bind(price_id)
    .bind(status)
    .bind(period_end)
    .bind(cancel_at_period_end)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::db)?;

    Ok(true)
}

async fn handle_invoice_payment_failed(tx: &mut Transaction<'_, Postgres>, obj: &Value) -> ApiResult<bool> {
    let customer_id = str_field(obj, "customer");
    let sub_id =
        str_field(obj, "subscription").or_else(|| nested_str(obj, &["parent", "subscription_details", "subscription"]));

    let Some(user_id) = resolve_user_id(tx, None, sub_id, customer_id).await? else {
        tracing::warn!("invoice.payment_failed could not match a FeltPrep user");
        return Ok(false);
    };

    sqlx::query(
        "UPDATE subscriptions \
         SET status = 'past_due', \
             stripe_subscription_id = COALESCE($2, stripe_subscription_id), \
             updated_at = now() \
         WHERE user_id = $1",
    )
    .bind(user_id)
    .bind(sub_id)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::db)?;

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stripe_signature_verifies_valid_rotated_and_rejects_tampered_or_stale() {
        let secret = "whsec_test_secret_1234567890";
        let body = br#"{"id":"evt_1","type":"customer.subscription.updated","data":{"object":{}}}"#;
        let now = 1_750_000_000_i64;
        let header = sign_stripe_payload(secret, now - 10, body);

        assert_eq!(verify_stripe_signature(&header, secret, body, now, 300), Ok(now - 10));

        // Multiple v1 tags (secret rotation): one bad + one valid succeeds.
        let rotated = format!("t={},v1={},{}", now - 10, "00".repeat(32), header.split_once(',').unwrap().1);
        assert_eq!(verify_stripe_signature(&rotated, secret, body, now, 300), Ok(now - 10));

        // Tampered body fails.
        assert!(verify_stripe_signature(&header, secret, b"{\"id\":\"evt_2\"}", now, 300).is_err());

        // Wrong secret fails.
        assert!(verify_stripe_signature(&header, "whsec_wrong", body, now, 300).is_err());

        // Outside replay window (past or future) fails.
        let old = sign_stripe_payload(secret, now - 301, body);
        assert!(verify_stripe_signature(&old, secret, body, now, 300).is_err());
        let future = sign_stripe_payload(secret, now + 301, body);
        assert!(verify_stripe_signature(&future, secret, body, now, 300).is_err());
    }

    #[test]
    fn scheduled_cancellation_reads_cancel_at_and_legacy_flag() {
        let end = 1_827_778_091_i64;
        let ts = |t: i64| DateTime::from_timestamp(t, 0);

        // Flexible billing mode / Customer Portal: cancel_at set, legacy flag false.
        let flexible = json!({ "current_period_end": end, "cancel_at": end, "cancel_at_period_end": false });
        assert_eq!(scheduled_cancellation(&flexible, "active"), (true, ts(end)));

        // Legacy shape: flag true, no cancel_at.
        let legacy = json!({ "current_period_end": end, "cancel_at": null, "cancel_at_period_end": true });
        assert_eq!(scheduled_cancellation(&legacy, "active"), (true, ts(end)));

        // Dashboard cancellation on an earlier custom date: access ends at cancel_at.
        let early = json!({ "items": { "data": [{ "current_period_end": end }] }, "cancel_at": end - 86_400 });
        assert_eq!(scheduled_cancellation(&early, "active"), (true, ts(end - 86_400)));

        // "Don't cancel" clears cancel_at; nothing pending.
        let renewed = json!({ "current_period_end": end, "cancel_at": null, "cancel_at_period_end": false });
        assert_eq!(scheduled_cancellation(&renewed, "active"), (false, ts(end)));

        // Already canceled: never reported as pending.
        assert_eq!(scheduled_cancellation(&flexible, "canceled"), (false, ts(end)));
    }

    #[test]
    fn stripe_status_mapping_covers_all_stripe_states() {
        assert_eq!(map_stripe_status("active"), "active");
        assert_eq!(map_stripe_status("trialing"), "trialing");
        assert_eq!(map_stripe_status("past_due"), "past_due");
        assert_eq!(map_stripe_status("unpaid"), "past_due");
        assert_eq!(map_stripe_status("incomplete"), "past_due");
        assert_eq!(map_stripe_status("canceled"), "canceled");
        assert_eq!(map_stripe_status("incomplete_expired"), "canceled");
        assert_eq!(map_stripe_status("paused"), "canceled");
        assert_eq!(map_stripe_status("unknown"), "none");
    }
}
