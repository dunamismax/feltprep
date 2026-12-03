//! Request-level security baseline: `Origin` checks on unsafe methods, hashed-IP rate
//! limiting, and standard response headers.
//!
//! Client addresses are never logged or stored. The limiter keys each client by
//! `SHA-256(process salt || IPv4 address or IPv6 /64 prefix)`, and the salt is random
//! per process, so the keys mean nothing outside this server's memory.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::Instant;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::error::ApiError;
use crate::state::AppState;

/// Paths authenticated by their own signature and exempt from the `Origin` check.
const ORIGIN_EXEMPT: &[&str] = &["/api/v1/billing/webhook"];

/// Rejects unsafe methods (`POST`, `PUT`, `PATCH`, `DELETE`) whose `Origin` is neither
/// this server's own host nor an explicitly allowed origin. Requests with no `Origin`
/// (CLI tools, server-to-server) pass unless `Sec-Fetch-Site` says a browser sent them
/// cross-site.
pub async fn origin_guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let unsafe_method = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if unsafe_method && !ORIGIN_EXEMPT.contains(&req.uri().path()) {
        if let Err(e) = check_origin(req.headers(), &state.config().allowed_origins) {
            return e.into_response();
        }
    }
    next.run(req).await
}

fn check_origin(headers: &HeaderMap, allowed: &[String]) -> Result<(), ApiError> {
    let forbidden = || ApiError::new(StatusCode::FORBIDDEN, "forbidden_origin", "cross-origin request refused");
    match headers.get(header::ORIGIN) {
        Some(origin) => {
            let origin = origin.to_str().map_err(|_| forbidden())?.trim_end_matches('/');
            if allowed.iter().any(|a| a == origin) {
                return Ok(());
            }
            let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).ok_or_else(forbidden)?;
            let origin_host = origin.split_once("://").map(|(_, h)| h).ok_or_else(forbidden)?;
            if origin_host.eq_ignore_ascii_case(host) {
                Ok(())
            } else {
                Err(forbidden())
            }
        }
        None => match headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            Some("cross-site") => Err(forbidden()),
            _ => Ok(()),
        },
    }
}

/// Rate-limit classes, each with its own bucket per client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// Every `/api/*` request.
    Api,
    /// Preflight, solve, resume, and import submissions.
    Compute,
    /// Authentication initiation and code verification endpoints.
    Auth,
}

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token-bucket limiter keyed by hashed client prefix. Capacity equals the
/// per-minute allowance, refilled continuously.
pub struct RateLimiter {
    salt: [u8; 16],
    api_per_min: u32,
    compute_per_min: u32,
    auth_per_min: u32,
    buckets: Mutex<HashMap<(Class, [u8; 32]), Bucket>>,
}

/// Above this many tracked clients, full buckets are swept out.
const SWEEP_THRESHOLD: usize = 10_000;

impl RateLimiter {
    pub fn new(api_per_min: u32, compute_per_min: u32, auth_per_min: u32) -> RateLimiter {
        RateLimiter {
            salt: *uuid::Uuid::new_v4().as_bytes(),
            api_per_min,
            compute_per_min,
            auth_per_min,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Hashes a client address into an opaque key (IPv6 grouped by `/64`).
    pub fn client_key(&self, ip: IpAddr) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(self.salt);
        match ip {
            IpAddr::V4(v4) => h.update(v4.octets()),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => h.update(v4.octets()),
                None => h.update(&v6.octets()[..8]),
            },
        }
        h.finalize().into()
    }

    /// Takes one token from `class`'s bucket for `key`, or returns the seconds until
    /// one is available.
    pub fn check(&self, class: Class, key: [u8; 32]) -> Result<(), u64> {
        let per_min = match class {
            Class::Api => self.api_per_min,
            Class::Compute => self.compute_per_min,
            Class::Auth => self.auth_per_min,
        } as f64;
        let rate = per_min / 60.0;
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        if buckets.len() > SWEEP_THRESHOLD {
            buckets.retain(|_, b| b.tokens + now.duration_since(b.last).as_secs_f64() * rate < per_min);
        }
        let b = buckets.entry((class, key)).or_insert(Bucket { tokens: per_min, last: now });
        b.tokens = (b.tokens + now.duration_since(b.last).as_secs_f64() * rate).min(per_min);
        b.last = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            Err(((1.0 - b.tokens) / rate).ceil() as u64)
        }
    }
}

/// The client address: the TCP peer, or behind a trusted proxy (Caddy) the last
/// `X-Forwarded-For` hop, which is the one the proxy itself appended.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>, trust_proxy: bool) -> Option<IpAddr> {
    if trust_proxy {
        if let Some(ip) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
        {
            return Some(ip);
        }
    }
    peer.map(|p| p.ip())
}

/// Middleware: one `Api` token per `/api/*` request, plus one `Compute` token for
/// compute submissions.
pub async fn rate_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if !path.starts_with("/api/") {
        return next.run(req).await;
    }
    let compute = req.method() == Method::POST
        && (path == "/api/v1/preflight"
            || path == "/api/v1/solves"
            || path == "/api/v1/reports/preflight"
            || path == "/api/v1/reports"
            || (path.starts_with("/api/v1/reports/") && path.ends_with("/resume"))
            || path == "/api/v1/solutions/import"
            || (path.starts_with("/api/v1/solutions/")
                && (path.ends_with("/resume") || path.ends_with("/exploit") || path.ends_with("/lock-fit"))));
    let auth_hit =
        req.method() == Method::GET && (path == "/api/v1/auth/google/start" || path == "/api/v1/auth/google/callback");
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    let Some(ip) = client_ip(req.headers(), peer, state.config().trust_proxy) else {
        return next.run(req).await;
    };
    let limiter = state.limiter();
    let key = limiter.client_key(ip);
    let mut verdict = limiter.check(Class::Api, key);
    if verdict.is_ok() && compute {
        verdict = limiter.check(Class::Compute, key);
    }
    if verdict.is_ok() && auth_hit {
        verdict = limiter.check(Class::Auth, key);
    }
    match verdict {
        Ok(()) => next.run(req).await,
        Err(retry) => ApiError::rate_limited(retry).into_response(),
    }
}

/// Middleware: security headers on every response. The strict CSP matches the static
/// bundle Caddy serves in production, so `--static-dir` runs behave the same.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
             connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'self'; \
             form-action 'self'; frame-ancestors 'none'",
        ),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin"));
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), microphone=(), geolocation=()"));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn same_host_and_allowed_origins_pass_foreign_ones_fail() {
        let allowed = vec!["https://feltprep.com".to_string()];
        assert!(check_origin(&headers(&[("origin", "http://127.0.0.1:4326"), ("host", "127.0.0.1:4326")]), &[]).is_ok());
        assert!(
            check_origin(&headers(&[("origin", "https://feltprep.com"), ("host", "127.0.0.1:4326")]), &allowed).is_ok()
        );
        assert!(
            check_origin(&headers(&[("origin", "https://evil.example"), ("host", "feltprep.com")]), &allowed).is_err()
        );
        assert!(check_origin(&headers(&[("origin", "null"), ("host", "feltprep.com")]), &[]).is_err());
        assert!(check_origin(&headers(&[]), &[]).is_ok(), "non-browser clients send no Origin");
        assert!(check_origin(&headers(&[("sec-fetch-site", "cross-site")]), &[]).is_err());
    }

    #[test]
    fn limiter_refills_and_reports_retry_after() {
        let l = RateLimiter::new(2, 1, 1);
        let k = l.client_key("203.0.113.9".parse().unwrap());
        assert!(l.check(Class::Api, k).is_ok());
        assert!(l.check(Class::Api, k).is_ok());
        let retry = l.check(Class::Api, k).unwrap_err();
        assert!((1..=30).contains(&retry), "retry {retry}");
        assert!(l.check(Class::Compute, k).is_ok(), "classes have separate buckets");
        assert!(l.check(Class::Auth, k).is_ok(), "auth class has its own bucket");
        let other = l.client_key("203.0.113.10".parse().unwrap());
        assert!(l.check(Class::Api, other).is_ok(), "clients have separate buckets");
    }

    #[test]
    fn ipv6_clients_share_a_slash_64_bucket_and_keys_hide_the_address() {
        let l = RateLimiter::new(1, 1, 1);
        let a = l.client_key("2001:db8:1:2::1".parse().unwrap());
        let b = l.client_key("2001:db8:1:2:ffff::9".parse().unwrap());
        let c = l.client_key("2001:db8:1:3::1".parse().unwrap());
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(RateLimiter::new(1, 1, 1).client_key("2001:db8:1:2::1".parse().unwrap()), a, "salted per process");
    }

    #[test]
    fn forwarded_for_is_used_only_behind_a_trusted_proxy() {
        let h = headers(&[("x-forwarded-for", "198.51.100.1, 203.0.113.7")]);
        let peer: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        assert_eq!(client_ip(&h, Some(peer), true), Some("203.0.113.7".parse().unwrap()));
        assert_eq!(client_ip(&h, Some(peer), false), Some(peer.ip()));
    }
}
