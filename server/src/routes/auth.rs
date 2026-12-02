//! Google OAuth 2.0 / OIDC authentication routes (`D-14`):
//! - `GET /api/v1/auth/me`
//! - `POST /api/v1/auth/logout`
//! - `GET /api/v1/auth/google/start`
//! - `GET /api/v1/auth/google/callback`
//!
//! Sign in with Google is the sole sign-in provider for hosted `feltprep.com`.

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;

use crate::auth::{
    self, clear_oauth_cookie, clear_session_cookie, ct_eq, extract_cookie, normalize_email, random_token,
    set_oauth_cookie, set_session_cookie, sign_cookie_payload, verify_cookie_payload, OptionalSession,
    SubscriptionView, UserView, OAUTH_COOKIE, SESSION_COOKIE,
};
use crate::config::Mode;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{self, StorageUsage};

#[derive(Serialize)]
pub struct AuthMeResponse {
    pub mode: Mode,
    pub authenticated: bool,
    pub is_owner: bool,
    pub can_solve: bool,
    pub user: Option<UserView>,
    pub subscription: Option<SubscriptionView>,
    pub storage: Option<StorageUsage>,
}

fn no_store_json<T: Serialize>(status: StatusCode, value: &T) -> Response {
    let mut resp = (status, Json(value)).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn safe_next_path(raw: Option<&str>) -> String {
    let Some(s) = raw.map(str::trim) else {
        return "/".to_string();
    };
    if s.starts_with('/') && !s.starts_with("//") && !s.contains('\\') && s.len() <= 512 {
        s.to_string()
    } else {
        "/".to_string()
    }
}

fn require_hosted_writable(state: &AppState) -> ApiResult<()> {
    if state.config().mode != Mode::Hosted {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "auth_disabled",
            "Google sign-in is only enabled in hosted mode; selfhost mode has no login wall",
        ));
    }
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    Ok(())
}

/// `GET /api/v1/auth/me`: current user, super-admin `is_owner` flag, entitlement (`can_solve`),
/// subscription, and storage usage.
pub async fn me(State(state): State<AppState>, OptionalSession(sess): OptionalSession) -> ApiResult<Response> {
    let cfg = state.config();
    let body = match cfg.mode {
        Mode::Selfhost => {
            let storage = store::user_storage_usage(state.db(), None, cfg.user_storage_bytes).await?;
            AuthMeResponse {
                mode: Mode::Selfhost,
                authenticated: false,
                is_owner: false,
                can_solve: true,
                user: None,
                subscription: None,
                storage: Some(storage),
            }
        }
        Mode::Hosted => match sess {
            Some(s) => {
                let quota = if s.is_owner { u64::MAX } else { cfg.user_storage_bytes };
                let storage = store::user_storage_usage(state.db(), Some(s.user.id), quota).await?;
                AuthMeResponse {
                    mode: Mode::Hosted,
                    authenticated: true,
                    is_owner: s.is_owner,
                    can_solve: s.can_solve,
                    user: Some(s.user),
                    subscription: Some(s.subscription),
                    storage: Some(storage),
                }
            }
            None => AuthMeResponse {
                mode: Mode::Hosted,
                authenticated: false,
                is_owner: false,
                can_solve: false,
                user: None,
                subscription: None,
                storage: None,
            },
        },
    };
    Ok(no_store_json(StatusCode::OK, &body))
}

/// `POST /api/v1/auth/logout`: revokes the current session and clears `fp_session`.
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if !state.config().candidate {
        if let Some(raw) = extract_cookie(&headers, SESSION_COOKIE) {
            auth::revoke_session_by_token(state.db(), &raw).await?;
        }
    }
    let mut resp = no_store_json(StatusCode::OK, &json!({ "ok": true }));
    resp.headers_mut().append(header::SET_COOKIE, clear_session_cookie(state.config().cookie_secure));
    Ok(resp)
}

#[derive(Serialize, Deserialize)]
struct OAuthCookieState {
    state: String,
    nonce: String,
    code_verifier: String,
    next: String,
    exp: i64,
}

#[derive(Deserialize)]
pub struct GoogleStartQuery {
    #[serde(default)]
    pub next: Option<String>,
}

/// `GET /api/v1/auth/google/start`: begins OAuth 2.0 / OIDC Authorization Code + PKCE (`S256`) flow.
pub async fn google_start(State(state): State<AppState>, Query(q): Query<GoogleStartQuery>) -> ApiResult<Response> {
    require_hosted_writable(&state)?;
    let cfg = state.config();
    let Some(google) = &cfg.google else {
        return Err(ApiError::unavailable(
            "oauth_not_configured",
            "Sign in with Google is not configured on this server",
        ));
    };

    let oauth_state = random_token(24);
    let nonce = random_token(24);
    let code_verifier = random_token(32);
    let challenge_digest: [u8; 32] = Sha256::digest(code_verifier.as_bytes()).into();
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_digest);
    let next = safe_next_path(q.next.as_deref());
    let redirect_uri = format!("{}/api/v1/auth/google/callback", cfg.public_url);

    let cookie_payload = serde_json::to_vec(&OAuthCookieState {
        state: oauth_state.clone(),
        nonce: nonce.clone(),
        code_verifier,
        next,
        exp: Utc::now().timestamp() + 600,
    })
    .map_err(|e| ApiError::internal("serialize oauth cookie", e))?;
    let signed = sign_cookie_payload(&cfg.session_secret, &cookie_payload);

    let mut auth_url = Url::parse(&google.auth_url).map_err(|e| ApiError::internal("parse google auth_url", e))?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", &google.client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("state", &oauth_state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");

    let mut resp = StatusCode::FOUND.into_response();
    let h = resp.headers_mut();
    h.insert(
        header::LOCATION,
        HeaderValue::from_str(auth_url.as_str()).map_err(|e| ApiError::internal("redirect header", e))?,
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.append(header::SET_COOKIE, set_oauth_cookie(&signed, cfg.cookie_secure));
    Ok(resp)
}

#[derive(Deserialize)]
pub struct GoogleCallbackQuery {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct GoogleTokenResponse {
    id_token: Option<String>,
}

#[derive(Deserialize)]
struct GoogleIdTokenClaims {
    sub: String,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    nonce: Option<String>,
}

fn with_cleared_oauth_cookie(mut resp: Response, secure: bool) -> Response {
    resp.headers_mut().append(header::SET_COOKIE, clear_oauth_cookie(secure));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// `GET /api/v1/auth/google/callback`: verifies PKCE, signed `state` + `nonce`, JWKS-signed
/// `id_token` + `email_verified`, links/creates account by verified email, and sets `fp_session`.
pub async fn google_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<GoogleCallbackQuery>,
) -> Response {
    let secure = state.config().cookie_secure;
    match google_callback_inner(&state, &headers, q).await {
        Ok(resp) => with_cleared_oauth_cookie(resp, secure),
        Err(err) => with_cleared_oauth_cookie(err.into_response(), secure),
    }
}

async fn google_callback_inner(state: &AppState, headers: &HeaderMap, q: GoogleCallbackQuery) -> ApiResult<Response> {
    require_hosted_writable(state)?;
    let cfg = state.config();
    let Some(google) = &cfg.google else {
        return Err(ApiError::unavailable(
            "oauth_not_configured",
            "Sign in with Google is not configured on this server",
        ));
    };

    if q.error.is_some() {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "oauth_cancelled", "Google sign-in was cancelled"));
    }
    let (Some(code), Some(got_state)) = (q.code.as_deref(), q.state.as_deref()) else {
        return Err(ApiError::bad_request("missing OAuth code or state"));
    };

    let raw_cookie = extract_cookie(headers, OAUTH_COOKIE)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "oauth_state_mismatch", "missing OAuth state cookie"))?;
    let payload = verify_cookie_payload(&cfg.session_secret, &raw_cookie).ok_or_else(|| {
        ApiError::new(StatusCode::BAD_REQUEST, "oauth_state_mismatch", "invalid OAuth state signature")
    })?;
    let cookie: OAuthCookieState = serde_json::from_slice(&payload)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "oauth_state_mismatch", "corrupt OAuth state"))?;

    if cookie.exp < Utc::now().timestamp() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "oauth_state_expired", "OAuth sign-in expired; try again"));
    }
    if !ct_eq(got_state.as_bytes(), cookie.state.as_bytes()) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "oauth_state_mismatch", "OAuth state mismatch"));
    }

    let redirect_uri = format!("{}/api/v1/auth/google/callback", cfg.public_url);
    let token_resp = state
        .http()
        .post(&google.token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", google.client_id.as_str()),
            ("client_secret", google.client_secret.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", cookie.code_verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| ApiError::internal("google token exchange", e))?;

    if !token_resp.status().is_success() {
        tracing::warn!(status = %token_resp.status(), "google token exchange rejected");
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "oauth_exchange_failed",
            "could not complete Google sign-in; try again",
        ));
    }

    let token_body: GoogleTokenResponse =
        token_resp.json().await.map_err(|e| ApiError::internal("parse google token response", e))?;
    let id_token = token_body.id_token.ok_or_else(|| {
        ApiError::new(StatusCode::UNAUTHORIZED, "oauth_exchange_failed", "Google did not return an ID token")
    })?;

    let claims = verify_google_id_token(state, google, &id_token, &cookie.nonce).await?;
    if claims.email_verified != Some(true) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "email_not_verified",
            "your Google account email must be verified to sign in",
        ));
    }
    let raw_email = claims.email.ok_or_else(|| {
        ApiError::new(StatusCode::FORBIDDEN, "email_not_verified", "Google ID token did not include an email")
    })?;
    let email = normalize_email(&raw_email)?;
    if claims.sub.trim().is_empty() {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "missing subject claim"));
    }

    let user =
        auth::link_or_create_oauth_user(state.db(), cfg, "google", claims.sub.trim(), &email, claims.name.as_deref())
            .await?;
    let raw_session = auth::create_session(state.db(), user.id, cfg.session_ttl_secs).await?;

    let mut resp = StatusCode::FOUND.into_response();
    let h = resp.headers_mut();
    h.insert(header::LOCATION, HeaderValue::from_str(&cookie.next).unwrap_or_else(|_| HeaderValue::from_static("/")));
    h.append(header::SET_COOKIE, set_session_cookie(&raw_session, cfg.session_ttl_secs, cfg.cookie_secure));
    Ok(resp)
}

async fn verify_google_id_token(
    state: &AppState,
    google: &crate::config::GoogleOAuthConfig,
    id_token: &str,
    expected_nonce: &str,
) -> ApiResult<GoogleIdTokenClaims> {
    let header = jsonwebtoken::decode_header(id_token)
        .map_err(|_| ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "malformed Google ID token"))?;
    if !matches!(header.alg, Algorithm::RS256 | Algorithm::ES256) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "unsupported ID token algorithm"));
    }

    let mut jwks =
        state.google_jwks(&google.jwks_url, false).await.map_err(|e| ApiError::internal("fetch google jwks", e))?;

    let jwk = match header.kid.as_deref() {
        Some(kid) => match jwks.find(kid) {
            Some(k) => k.clone(),
            None => {
                // Retry once on unknown `kid` to pick up Google JWKS key rotation seamlessly.
                jwks = state
                    .google_jwks(&google.jwks_url, true)
                    .await
                    .map_err(|e| ApiError::internal("refresh google jwks", e))?;
                jwks.find(kid)
                    .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "unknown signing key"))?
                    .clone()
            }
        },
        None => jwks
            .keys
            .first()
            .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "empty JWKS"))?
            .clone(),
    };

    let decoding_key = DecodingKey::from_jwk(&jwk)
        .map_err(|_| ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "invalid JWK key"))?;
    let mut validation = Validation::new(header.alg);
    validation.set_audience(&[&google.client_id]);
    validation.set_issuer(&google.issuers);
    validation.validate_exp = true;

    let data = jsonwebtoken::decode::<GoogleIdTokenClaims>(id_token, &decoding_key, &validation).map_err(|_| {
        ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "Google ID token signature or claims invalid")
    })?;

    let got_nonce = data.claims.nonce.as_deref().unwrap_or("");
    if !ct_eq(got_nonce.as_bytes(), expected_nonce.as_bytes()) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "invalid_id_token", "OIDC nonce mismatch"));
    }
    Ok(data.claims)
}
