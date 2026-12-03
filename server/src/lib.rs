//! `feltprep-api`: FeltPrep's native Rust API server.
//!
//! Axum over Tokio for HTTP and SSE; every solve on a dedicated Rayon pool
//! ([`jobs`]); PostgreSQL 18 for job and solution metadata ([`store`]); `.fpsol`
//! archives, warm-start checkpoints, and a memory-bounded LRU [`cache`] of loaded
//! `SolutionView` instances. See `docs/api.md`.

pub mod auth;
pub mod cache;
pub mod config;
pub mod counts;
pub mod db;
pub mod error;
pub mod extract;
pub mod jobs;
pub mod reports;
pub mod routes;
pub mod security;
pub mod state;
pub mod store;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, patch, post};
use axum::{middleware, Router};
use tower_http::trace::TraceLayer;

use crate::state::AppState;

/// Builds the full router: API, health, optional static bundle, and the security
/// middleware stack (headers → origin check → rate limit → handler).
pub fn router(state: AppState) -> Router {
    let max_body = state.config().max_body_bytes;
    let max_import = state.config().max_import_bytes;

    let standard = Router::new()
        .route("/healthz", get(routes::health::healthz))
        .route("/api/v1/config", get(routes::meta::config))
        .route("/api/v1/auth/me", get(routes::auth::me))
        .route("/api/v1/auth/logout", post(routes::auth::logout))
        .route("/api/v1/auth/google/start", get(routes::auth::google_start))
        .route("/api/v1/auth/google/callback", get(routes::auth::google_callback))
        .route("/api/v1/billing/checkout", post(routes::billing::checkout))
        .route("/api/v1/billing/portal", post(routes::billing::portal))
        .route("/api/v1/billing/webhook", post(routes::billing::webhook))
        .route("/api/v1/admin/overview", get(routes::admin::overview))
        .route("/api/v1/admin/users/{id}/access", patch(routes::admin::update_user_access))
        .route("/api/v1/preflight", post(routes::solves::preflight))
        .route("/api/v1/solves", post(routes::solves::create).get(routes::solves::list))
        .route("/api/v1/solves/{id}", get(routes::solves::get))
        .route("/api/v1/solves/{id}/events", get(routes::solves::events))
        .route("/api/v1/solves/{id}/cancel", post(routes::solves::cancel))
        .route("/api/v1/reports/subsets", get(routes::reports::subsets))
        .route("/api/v1/reports/preflight", post(routes::reports::preflight))
        .route("/api/v1/reports", post(routes::reports::create).get(routes::reports::list))
        .route(
            "/api/v1/reports/{id}",
            get(routes::reports::get).patch(routes::reports::patch).delete(routes::reports::delete),
        )
        .route("/api/v1/reports/{id}/aggregate", get(routes::reports::aggregate))
        .route("/api/v1/reports/{id}/events", get(routes::reports::events))
        .route("/api/v1/reports/{id}/pause", post(routes::reports::pause))
        .route("/api/v1/reports/{id}/resume", post(routes::reports::resume))
        .route("/api/v1/reports/{id}/cancel", post(routes::reports::cancel))
        .route("/api/v1/solutions", get(routes::solutions::list))
        .route("/api/v1/solutions/featured", get(routes::solutions::featured))
        .route(
            "/api/v1/solutions/{id}",
            get(routes::solutions::get).patch(routes::solutions::patch).delete(routes::solutions::delete),
        )
        .route("/api/v1/solutions/{id}/resume", post(routes::solves::resume))
        .route("/api/v1/solutions/{id}/exploit", post(routes::solutions::exploit))
        .route("/api/v1/solutions/{id}/lock-fit", post(routes::solutions::lock_fit))
        .route("/api/v1/solutions/{id}/export", get(routes::solutions::export))
        .route("/api/v1/solutions/{id}/resolve", get(routes::solutions::resolve_line))
        .route("/api/v1/solutions/{id}/drill", get(routes::solutions::drill))
        .route("/api/v1/solutions/{id}/nodes/{node}", get(routes::solutions::node))
        .route("/api/v1/solutions/{id}/nodes/{node}/analysis", get(routes::solutions::analysis))
        .route("/api/v1/solutions/{id}/nodes/{node}/blockers", get(routes::solutions::blockers))
        .route("/api/v1/solutions/{id}/nodes/{node}/runouts", get(routes::solutions::runouts))
        .fallback(routes::static_files::serve)
        .layer(DefaultBodyLimit::max(max_body));

    let imports = Router::new()
        .route("/api/v1/solutions/import", post(routes::solutions::import))
        .layer(DefaultBodyLimit::max(max_import));

    standard
        .merge(imports)
        .layer(middleware::from_fn_with_state(state.clone(), security::rate_limit))
        .layer(middleware::from_fn_with_state(state.clone(), security::origin_guard))
        .layer(middleware::from_fn(security::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
