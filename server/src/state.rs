//! Shared application state handed to every handler.

use std::sync::Arc;
use std::time::Instant;

use sqlx::PgPool;
use tokio::sync::{watch, Semaphore};

use crate::cache::SolutionCache;
use crate::config::Config;
use crate::jobs::JobManager;
use crate::security::RateLimiter;

/// Preflight builds the whole game tree, so only this many run at once.
const PREFLIGHT_PERMITS: usize = 2;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    db: PgPool,
    jobs: JobManager,
    cache: SolutionCache,
    limiter: RateLimiter,
    started: Instant,
    shutdown: watch::Receiver<bool>,
    preflight: Semaphore,
}

impl AppState {
    pub fn new(config: Config, db: PgPool, jobs: JobManager, shutdown: watch::Receiver<bool>) -> AppState {
        let limiter = RateLimiter::new(config.rate_limit_per_min, config.compute_rate_limit_per_min);
        let cache = SolutionCache::new(config.data_dir.clone(), config.cache_mem_bytes);
        AppState(Arc::new(Inner {
            config,
            db,
            jobs,
            cache,
            limiter,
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
    pub fn cache(&self) -> &SolutionCache {
        &self.0.cache
    }
    pub fn limiter(&self) -> &RateLimiter {
        &self.0.limiter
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
