//! `GET /healthz`: liveness, database, schema readiness and queue occupancy.

use std::time::Duration;

use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::db::schema_status;
use crate::state::AppState;

pub async fn healthz(State(state): State<AppState>) -> Response {
    let db = state.db();
    let db_ok =
        matches!(tokio::time::timeout(Duration::from_secs(2), sqlx::query("SELECT 1").execute(db)).await, Ok(Ok(_)));
    let schema = if db_ok { schema_status(db).await } else { "unknown" };
    let healthy = db_ok && schema == "ok";
    let cfg = state.config();
    let q = state.jobs().stats();
    let c = state.cache().stats();
    let body = json!({
        "status": if healthy { "ok" } else { "degraded" },
        "revision": cfg.revision,
        "engine_version": engine::VERSION,
        "database": if db_ok { "ok" } else { "error" },
        "schema": schema,
        "mode": cfg.mode,
        "candidate": cfg.candidate,
        "accepting_solves": state.jobs().is_accepting(),
        "active_solves": q.active_solves,
        "queued_solves": q.queued_solves,
        "memory_budget_mb": cfg.memory_budget_mb(),
        "memory_reserved_mb": q.reserved_bytes.div_ceil(1 << 20),
        "cache_entries": c.entries,
        "cache_used_mb": c.used_bytes.div_ceil(1 << 20),
        "cache_budget_mb": c.budget_bytes >> 20,
        "cache_hits": c.hits,
        "cache_misses": c.misses,
        "cache_evictions": c.evictions,
        "cache_hit_rate": crate::counts::cache_hit_rate(c.hits, c.misses),
        "threads": cfg.threads,
        "uptime_seconds": state.uptime_secs(),
    });
    let status = if healthy { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let mut resp = (status, Json(body)).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}
