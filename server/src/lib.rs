//! `feltprep-api`: FeltPrep's native Rust API server.
//!
//! Axum over Tokio for HTTP and SSE; every solve on a dedicated Rayon pool
//! ([`jobs`]); PostgreSQL 18 for job and (from P1.3) solution metadata; `.fpsol`
//! archives and warm-start checkpoints on disk. See `docs/api.md`.

pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod extract;
pub mod jobs;
pub mod routes;
pub mod security;
pub mod state;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::{middleware, Router};
use tower_http::trace::TraceLayer;

use crate::state::AppState;

/// Builds the full router: API, health, optional static bundle, and the security
/// middleware stack (headers → origin check → rate limit → handler).
pub fn router(state: AppState) -> Router {
    let max_body = state.config().max_body_bytes;
    Router::new()
        .route("/healthz", get(routes::health::healthz))
        .route("/api/v1/config", get(routes::meta::config))
        .route("/api/v1/preflight", post(routes::solves::preflight))
        .route("/api/v1/solves", post(routes::solves::create).get(routes::solves::list))
        .route("/api/v1/solves/{id}", get(routes::solves::get))
        .route("/api/v1/solves/{id}/events", get(routes::solves::events))
        .route("/api/v1/solves/{id}/cancel", post(routes::solves::cancel))
        .route("/api/v1/solutions/{id}/resume", post(routes::solves::resume))
        .fallback(routes::static_files::serve)
        .layer(DefaultBodyLimit::max(max_body))
        .layer(middleware::from_fn_with_state(state.clone(), security::rate_limit))
        .layer(middleware::from_fn_with_state(state.clone(), security::origin_guard))
        .layer(middleware::from_fn(security::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
