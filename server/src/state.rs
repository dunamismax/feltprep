//! Shared application state handed to every handler.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use sqlx::PgPool;
use tokio::sync::{watch, Mutex, Semaphore};

use crate::cache::SolutionCache;
use crate::config::Config;
use crate::jobs::JobManager;
use crate::reports::ReportRunner;
use crate::security::RateLimiter;

/// Preflight builds the whole game tree, so only this many run at once.
const PREFLIGHT_PERMITS: usize = 2;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct CachedJwks {
    fetched_at: Instant,
    set: JwkSet,
}

struct Inner {
    config: Config,
    db: PgPool,
    jobs: JobManager,
    reports: ReportRunner,
    cache: SolutionCache,
    limiter: RateLimiter,
    http: reqwest::Client,
    jwks: Mutex<Option<CachedJwks>>,
    started: Instant,
    shutdown: watch::Receiver<bool>,
    preflight: Semaphore,
}

impl AppState {
    pub fn new(config: Config, db: PgPool, jobs: JobManager, shutdown: watch::Receiver<bool>) -> AppState {
        let limiter = RateLimiter::new(
            config.rate_limit_per_min,
            config.compute_rate_limit_per_min,
            config.auth_rate_limit_per_min,
        );
        let cache = SolutionCache::new(config.data_dir.clone(), config.cache_mem_bytes);
        let reports = ReportRunner::new(db.clone(), jobs.clone(), !config.candidate);
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("build outbound HTTP client");
        AppState(Arc::new(Inner {
            config,
            db,
            jobs,
            reports,
            cache,
            limiter,
            http,
            jwks: Mutex::new(None),
            started: Instant::now(),
            shutdown,
            preflight: Semaphore::new(PREFLIGHT_PERMITS),
        }))
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }
    pub fn db(&self) -> &PgPool {
        &self.0.db
    }
    pub fn jobs(&self) -> &JobManager {
        &self.0.jobs
    }
    pub fn reports(&self) -> &ReportRunner {
        &self.0.reports
    }
    pub fn cache(&self) -> &SolutionCache {
        &self.0.cache
    }
    pub fn limiter(&self) -> &RateLimiter {
        &self.0.limiter
    }
    pub fn http(&self) -> &reqwest::Client {
        &self.0.http
    }

    /// Returns cached Google JWKS keys (TTL 1 hour), or refreshes when `force_refresh` is true.
    pub async fn google_jwks(&self, jwks_url: &str, force_refresh: bool) -> Result<JwkSet, String> {
        let mut guard = self.0.jwks.lock().await;
        if !force_refresh {
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < Duration::from_secs(3600) {
                    return Ok(cached.set.clone());
                }
            }
        }
        let resp = self.0.http.get(jwks_url).send().await.map_err(|e| format!("failed to fetch OIDC JWKS: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("OIDC JWKS endpoint returned HTTP {}", resp.status()));
        }
        let set: JwkSet = resp.json().await.map_err(|e| format!("invalid OIDC JWKS payload: {e}"))?;
        *guard = Some(CachedJwks { fetched_at: Instant::now(), set: set.clone() });
        Ok(set)
    }

    pub fn uptime_secs(&self) -> u64 {
        self.0.started.elapsed().as_secs()
    }
    /// Flips to `true` when the server begins shutting down; SSE streams end on it.
    pub fn shutdown_signal(&self) -> watch::Receiver<bool> {
        self.0.shutdown.clone()
    }
    pub fn preflight_gate(&self) -> &Semaphore {
        &self.0.preflight
    }
}
