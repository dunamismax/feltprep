//! Sessions, cookies, token hashing, user/subscription records, and route extractors.
//!
//! - `selfhost` (D-13/D-14): the local operator bypasses accounts and subscriptions cleanly;
//!   private jobs and solutions carry `user_id = NULL`.
//! - `hosted` (`feltprep.com`): compute and private-write endpoints require a valid
//!   `fp_session` cookie AND either an active/trialing subscription or the `owner` role
//!   (`401 unauthenticated` when signed out, `402 subscription_required` when unsubscribed).
//!   Public read endpoints use [`Viewer`], allowing unauthenticated visitors to inspect
//!   bundled `is_featured = true` examples (`D-5`) while isolating private solutions strictly
//!   to their owning `user_id` (`404` across users).

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use rand::Rng;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::config::{Config, Mode};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

/// Session cookie name (`HttpOnly`, `SameSite=Lax`, `Secure` outside loopback).
pub const SESSION_COOKIE: &str = "fp_session";
/// Signed short-lived Google OAuth state/nonce/PKCE cookie name.
pub const OAUTH_COOKIE: &str = "fp_oauth";

/// Generates `n_bytes` of OS-CSPRNG randomness encoded as URL-safe base64 (no padding).
pub fn random_token(n_bytes: usize) -> String {
    let mut buf = vec![0u8; n_bytes];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn sha256_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

pub fn hash_session_token(raw_token: &str) -> [u8; 32] {
    sha256_parts(&[b"feltprep:session:v1:", raw_token.as_bytes()])
}

/// Constant-time byte-slice equality (returns `false` immediately only when lengths differ).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// Signs `payload` with HMAC-SHA256 using `secret`, returning `base64url(payload).base64url(mac)`.
pub fn sign_cookie_payload(secret: &[u8], payload: &[u8]) -> String {
    let encoded = URL_SAFE_NO_PAD.encode(payload);
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(encoded.as_bytes());
    let tag = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{encoded}.{tag}")
}

/// Verifies a signed cookie value in constant time and returns the decoded payload bytes.
pub fn verify_cookie_payload(secret: &[u8], raw: &str) -> Option<Vec<u8>> {
    let (encoded, tag_b64) = raw.split_once('.')?;
    let provided = URL_SAFE_NO_PAD.decode(tag_b64).ok()?;
    let mut mac = HmacSha256::new_from_slice(secret).ok()?;
    mac.update(encoded.as_bytes());
    let expected = mac.finalize().into_bytes();
    if !ct_eq(expected.as_slice(), &provided) {
        return None;
    }
    URL_SAFE_NO_PAD.decode(encoded).ok()
}

/// Reads the first cookie named `name` from `Cookie` request headers.
pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(s) = val.to_str() else { continue };
        for pair in s.split(';') {
            let Some((k, v)) = pair.trim().split_once('=') else { continue };
            if k.trim() == name {
                let v = v.trim();
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

pub fn build_cookie(name: &str, value: &str, path: &str, max_age_secs: u64, secure: bool) -> HeaderValue {
    let mut s = format!("{name}={value}; Path={path}; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}");
    if secure {
        s.push_str("; Secure");
    }
    HeaderValue::from_str(&s).expect("cookie header contains only ASCII tokens")
}

pub fn set_session_cookie(token: &str, ttl_secs: u64, secure: bool) -> HeaderValue {
    build_cookie(SESSION_COOKIE, token, "/", ttl_secs, secure)
}

pub fn clear_session_cookie(secure: bool) -> HeaderValue {
    build_cookie(SESSION_COOKIE, "", "/", 0, secure)
}

pub fn set_oauth_cookie(signed: &str, secure: bool) -> HeaderValue {
    build_cookie(OAUTH_COOKIE, signed, "/api/v1/auth/google", 600, secure)
}

pub fn clear_oauth_cookie(secure: bool) -> HeaderValue {
    build_cookie(OAUTH_COOKIE, "", "/api/v1/auth/google", 0, secure)
}

/// Validates and normalizes an email address (trimmed, lowercase).
pub fn normalize_email(raw: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 254 {
        return Err(ApiError::invalid_config("enter a valid email address"));
    }
    if trimmed.bytes().any(|b| b <= 0x20 || b >= 0x7f) {
        return Err(ApiError::invalid_config("email address contains invalid characters"));
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(ApiError::invalid_config("enter a valid email address"));
    };
    if local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(ApiError::invalid_config("enter a valid email address"));
    }
    Ok(trimmed.to_ascii_lowercase())
}

#[derive(Clone, Debug, Serialize)]
pub struct UserView {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubscriptionView {
    pub status: String,
    pub current_period_end: Option<DateTime<Utc>>,
    pub cancel_at_period_end: bool,
    pub has_billing_portal: bool,
    pub plan: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AuthSession {
    pub session_id: Uuid,
    pub user: UserView,
    pub subscription: SubscriptionView,
    pub is_owner: bool,
    pub can_solve: bool,
}

#[derive(sqlx::FromRow)]
struct SessionLookupRow {
    session_id: Uuid,
    user_id: Uuid,
    email: String,
    display_name: String,
    role: String,
    created_at: DateTime<Utc>,
    sub_status: String,
    current_period_end: Option<DateTime<Utc>>,
    cancel_at_period_end: bool,
    has_stripe_customer: bool,
    stripe_price_id: Option<String>,
}

pub fn is_entitled(role: &str, sub_status: &str) -> bool {
    role == "owner" || matches!(sub_status, "active" | "trialing")
}

/// Resolves the active session from `fp_session`, if present, unexpired, and unrevoked.
pub async fn resolve_session(db: &PgPool, cfg: &Config, headers: &HeaderMap) -> ApiResult<Option<AuthSession>> {
    let Some(raw) = extract_cookie(headers, SESSION_COOKIE) else {
        return Ok(None);
    };
    let digest = hash_session_token(&raw);
    let row = sqlx::query_as::<_, SessionLookupRow>(
        "SELECT s.id AS session_id, u.id AS user_id, u.email, u.display_name, u.role, u.created_at, \
                COALESCE(sub.status, 'none') AS sub_status, sub.current_period_end, \
                COALESCE(sub.cancel_at_period_end, false) AS cancel_at_period_end, \
                (sub.stripe_customer_id IS NOT NULL) AS has_stripe_customer, \
                sub.stripe_price_id \
         FROM sessions s \
         JOIN users u ON u.id = s.user_id \
         LEFT JOIN subscriptions sub ON sub.user_id = u.id \
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()",
    )
    .bind(digest.as_slice())
    .fetch_optional(db)
    .await
    .map_err(ApiError::db)?;

    let Some(r) = row else {
        return Ok(None);
    };
    let effective_role = if cfg.is_owner_email(&r.email) { "owner".to_string() } else { r.role };
    let is_owner = effective_role == "owner";
    let can_solve = is_entitled(&effective_role, &r.sub_status);
    let plan = r
        .stripe_price_id
        .as_deref()
        .and_then(|pid| cfg.stripe.as_ref().and_then(|s| s.plan_for_price(pid)))
        .map(str::to_string);
    Ok(Some(AuthSession {
        session_id: r.session_id,
        user: UserView {
            id: r.user_id,
            email: r.email,
            display_name: r.display_name,
            role: effective_role,
            created_at: r.created_at,
        },
        subscription: SubscriptionView {
            status: r.sub_status,
            current_period_end: r.current_period_end,
            cancel_at_period_end: r.cancel_at_period_end,
            has_billing_portal: cfg.billing_enabled() && r.has_stripe_customer,
            plan,
        },
        is_owner,
        can_solve,
    }))
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    email: String,
    display_name: String,
    role: String,
    created_at: DateTime<Utc>,
}

/// Resolves a Google OAuth sign-in by `(provider, subject)` or links it to an existing user
/// with the same verified lowercase email (creating the user if new).
pub async fn link_or_create_oauth_user(
    db: &PgPool,
    cfg: &Config,
    provider: &str,
    subject: &str,
    verified_email: &str,
    display_name: Option<&str>,
) -> ApiResult<UserView> {
    let want_owner = cfg.is_owner_email(verified_email);
    let initial_role = if want_owner { "owner" } else { "member" };
    let name = display_name.map(str::trim).unwrap_or("");

    let mut tx = db.begin().await.map_err(ApiError::db)?;

    let existing_linked: Option<(Uuid,)> =
        sqlx::query_as("SELECT user_id FROM oauth_identities WHERE provider = $1 AND provider_subject = $2")
            .bind(provider)
            .bind(subject)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::db)?;

    let user = if let Some((uid,)) = existing_linked {
        sqlx::query_as::<_, UserRow>(
            "UPDATE users SET \
                 display_name = CASE WHEN display_name = '' AND $2 <> '' THEN $2 ELSE display_name END, \
                 role = CASE WHEN $3 THEN 'owner' ELSE role END, \
                 updated_at = now() \
             WHERE id = $1 \
             RETURNING id, email, display_name, role, created_at",
        )
        .bind(uid)
        .bind(name)
        .bind(want_owner)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::db)?
    } else {
        let new_id = Uuid::new_v4();
        let row = sqlx::query_as::<_, UserRow>(
            "INSERT INTO users (id, email, display_name, role) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (email) DO UPDATE SET \
                 display_name = CASE WHEN users.display_name = '' AND EXCLUDED.display_name <> '' \
                                     THEN EXCLUDED.display_name ELSE users.display_name END, \
                 role = CASE WHEN $5 THEN 'owner' ELSE users.role END, \
                 updated_at = now() \
             RETURNING id, email, display_name, role, created_at",
        )
        .bind(new_id)
        .bind(verified_email)
        .bind(name)
        .bind(initial_role)
        .bind(want_owner)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::db)?;

        sqlx::query(
            "INSERT INTO oauth_identities (provider, provider_subject, user_id, email) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (provider, provider_subject) DO NOTHING",
        )
        .bind(provider)
        .bind(subject)
        .bind(row.id)
        .bind(verified_email)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::db)?;

        row
    };

    sqlx::query("INSERT INTO subscriptions (user_id, status) VALUES ($1, 'none') ON CONFLICT (user_id) DO NOTHING")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::db)?;

    tx.commit().await.map_err(ApiError::db)?;
    Ok(UserView {
        id: user.id,
        email: user.email,
        display_name: user.display_name,
        role: user.role,
        created_at: user.created_at,
    })
}

/// Issues a new session row (storing only its SHA-256 hash) and returns the raw cookie token.
pub async fn create_session(db: &PgPool, user_id: Uuid, ttl_secs: u64) -> ApiResult<String> {
    let raw = random_token(32);
    let digest = hash_session_token(&raw);
    let expires_at = Utc::now() + chrono::TimeDelta::seconds(ttl_secs.min(i64::MAX as u64) as i64);
    sqlx::query("INSERT INTO sessions (id, user_id, token_hash, expires_at) VALUES ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(user_id)
        .bind(digest.as_slice())
        .bind(expires_at)
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    Ok(raw)
}

/// Revokes a session by its raw cookie token (no-op if unknown or already revoked).
pub async fn revoke_session_by_token(db: &PgPool, raw: &str) -> ApiResult<()> {
    let digest = hash_session_token(raw);
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE token_hash = $1 AND revoked_at IS NULL")
        .bind(digest.as_slice())
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct SubscriptionRow {
    status: String,
    current_period_end: Option<DateTime<Utc>>,
    cancel_at_period_end: bool,
    has_stripe_customer: bool,
    stripe_price_id: Option<String>,
}

/// Loads subscription view for `user_id`.
pub async fn get_subscription(db: &PgPool, cfg: &Config, user_id: Uuid) -> ApiResult<SubscriptionView> {
    let row = sqlx::query_as::<_, SubscriptionRow>(
        "SELECT status, current_period_end, cancel_at_period_end, \
                (stripe_customer_id IS NOT NULL) AS has_stripe_customer, stripe_price_id \
         FROM subscriptions WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(ApiError::db)?;
    match row {
        Some(r) => {
            let plan = r
                .stripe_price_id
                .as_deref()
                .and_then(|pid| cfg.stripe.as_ref().and_then(|s| s.plan_for_price(pid)))
                .map(str::to_string);
            Ok(SubscriptionView {
                status: r.status,
                current_period_end: r.current_period_end,
                cancel_at_period_end: r.cancel_at_period_end,
                has_billing_portal: cfg.billing_enabled() && r.has_stripe_customer,
                plan,
            })
        }
        None => Ok(SubscriptionView {
            status: "none".to_string(),
            current_period_end: None,
            cancel_at_period_end: false,
            has_billing_portal: false,
            plan: None,
        }),
    }
}

/// An entitled caller: allowed to solve and to read/mutate their own jobs and solutions.
///
/// - `selfhost`: always allowed with `user_id = None`.
/// - `hosted`: `401 unauthenticated` when signed out; `402 subscription_required` when
///   signed in without an active/trialing subscription or `owner` super-admin role.
#[derive(Clone, Copy, Debug)]
pub struct Entitled {
    /// Owning user, or `None` for the self-hosted operator.
    pub user_id: Option<Uuid>,
    /// True for a hosted super-admin (`owner` role) — bypasses per-user storage quota caps.
    pub is_owner: bool,
}

impl Entitled {
    /// Per-user storage quota for this caller (`u64::MAX` for hosted super admins).
    pub fn effective_quota_bytes(self, default_quota: u64) -> u64 {
        if self.is_owner {
            u64::MAX
        } else {
            default_quota
        }
    }
}

impl FromRequestParts<AppState> for Entitled {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.config().mode {
            Mode::Selfhost => Ok(Entitled { user_id: None, is_owner: false }),
            Mode::Hosted => {
                let Some(sess) = resolve_session(state.db(), state.config(), &parts.headers).await? else {
                    return Err(ApiError::unauthenticated());
                };
                if !sess.can_solve {
                    return Err(ApiError::subscription_required());
                }
                Ok(Entitled { user_id: Some(sess.user.id), is_owner: sess.is_owner })
            }
        }
    }
}

/// Super-admin (`owner` role) extractor for `/api/v1/admin/*` routes.
///
/// - `selfhost`: always allowed for the local operator.
/// - `hosted`: `401 unauthenticated` when signed out, `403 forbidden` for non-owner accounts.
#[derive(Clone, Copy, Debug)]
pub struct RequireOwner {
    pub user_id: Option<Uuid>,
}

impl FromRequestParts<AppState> for RequireOwner {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.config().mode {
            Mode::Selfhost => Ok(RequireOwner { user_id: None }),
            Mode::Hosted => {
                let Some(sess) = resolve_session(state.db(), state.config(), &parts.headers).await? else {
                    return Err(ApiError::unauthenticated());
                };
                if !sess.is_owner {
                    return Err(ApiError::forbidden("super-admin owner access required"));
                }
                Ok(RequireOwner { user_id: Some(sess.user.id) })
            }
        }
    }
}

/// A read-only viewer for solution library and inspection routes.
///
/// Always allowed to inspect `is_featured = true` examples (`D-5`); private solutions
/// require either `can_read_unowned` (self-host operator) or a matching signed-in `user_id`.
#[derive(Clone, Copy, Debug)]
pub struct Viewer {
    pub user_id: Option<Uuid>,
    pub can_read_unowned: bool,
}

impl Viewer {
    pub fn can_access_solution(self, is_featured: bool, owner: Option<Uuid>) -> bool {
        if is_featured {
            return true;
        }
        match (self.user_id, owner) {
            (Some(uid), Some(o)) => uid == o,
            (None, None) => self.can_read_unowned,
            _ => false,
        }
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.config().mode {
            Mode::Selfhost => Ok(Viewer { user_id: None, can_read_unowned: true }),
            Mode::Hosted => {
                let sess = resolve_session(state.db(), state.config(), &parts.headers).await?;
                Ok(Viewer { user_id: sess.map(|s| s.user.id), can_read_unowned: false })
            }
        }
    }
}

/// Optional authenticated session for `/api/v1/auth/me` and future billing routes.
#[derive(Clone, Debug)]
pub struct OptionalSession(pub Option<AuthSession>);

impl FromRequestParts<AppState> for OptionalSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        if state.config().mode != Mode::Hosted {
            return Ok(OptionalSession(None));
        }
        Ok(OptionalSession(resolve_session(state.db(), state.config(), &parts.headers).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_cookie_roundtrips_and_rejects_tampering() {
        let secret = b"0123456789abcdef0123456789abcdef";
        let payload = br#"{"state":"abc","nonce":"xyz"}"#;
        let signed = sign_cookie_payload(secret, payload);
        assert_eq!(verify_cookie_payload(secret, &signed).as_deref(), Some(payload.as_slice()));
        let mut bad = signed.clone();
        bad.push('A');
        assert!(verify_cookie_payload(secret, &bad).is_none());
        assert!(verify_cookie_payload(b"different-secret-key-1234", &signed).is_none());
    }

    #[test]
    fn email_normalization_and_validation() {
        assert_eq!(normalize_email("  Alice@Example.COM ").unwrap(), "alice@example.com");
        assert!(normalize_email("").is_err());
        assert!(normalize_email("not-an-email").is_err());
        assert!(normalize_email("a@b").is_err());
        assert!(normalize_email("a@b..com").is_err());
        assert!(normalize_email("a b@example.com").is_err());
    }

    #[test]
    fn cookie_extraction_reads_named_cookie() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("other=1; fp_session=tok_abc-123; z=9"));
        assert_eq!(extract_cookie(&h, SESSION_COOKIE).as_deref(), Some("tok_abc-123"));
        assert!(extract_cookie(&h, "missing").is_none());
    }
}
