//! Preflight, solve submission, status, SSE progress, cancel, and "Solve Deeper".

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use engine::config::SolveConfig;
use engine::query::{tree_stats, TreeStats};
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::auth::Entitled;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::jobs::{
    admission_bytes, metric_for, payoff_unit_for, Job, JobEvent, JobKind, JobStatus, JobView, NewJob, ResultView,
    Storage,
};
use crate::state::AppState;

/// Range strings longer than this are refused before parsing.
const MAX_RANGE_CHARS: usize = 8192;
/// Most `[[locks]]` one config may carry.
const MAX_LOCKS: usize = 64;
/// Maximum raise cap accepted by the HTTP API before building a tree.
const MAX_RAISE_CAP: u32 = 8;
/// Maximum bet/raise/donk sizes per street table accepted by the HTTP API.
const MAX_SIZINGS_PER_TABLE: usize = 10;

/// Checks a client-supplied config beyond `SolveConfig::validate`: server caps, and
/// refusing approximations the engine does not implement (D-1).
pub fn check_config(cfg: &SolveConfig, max_iterations: u64) -> ApiResult<()> {
    if cfg.oop_range.len() > MAX_RANGE_CHARS || cfg.ip_range.len() > MAX_RANGE_CHARS {
        return Err(ApiError::invalid_config(format!("range strings are limited to {MAX_RANGE_CHARS} characters")));
    }
    if cfg.locks.len() > MAX_LOCKS {
        return Err(ApiError::invalid_config(format!("at most {MAX_LOCKS} node locks per spot")));
    }
    if cfg.raise_cap > MAX_RAISE_CAP {
        return Err(ApiError::invalid_config(format!("raise_cap must be <= {MAX_RAISE_CAP}, got {}", cfg.raise_cap)));
    }
    for (who, ps) in [("oop", &cfg.sizings.oop), ("ip", &cfg.sizings.ip)] {
        for (st, ss) in [("flop", &ps.flop), ("turn", &ps.turn), ("river", &ps.river)] {
            for (kind, tbl) in [("bet", &ss.bet), ("raise", &ss.raise), ("donk", &ss.donk)] {
                if tbl.percents.len() > MAX_SIZINGS_PER_TABLE {
                    return Err(ApiError::invalid_config(format!(
                        "sizings.{who}.{st}.{kind} has {} sizings; at most {MAX_SIZINGS_PER_TABLE} per sizing table",
                        tbl.percents.len()
                    )));
                }
            }
        }
    }
    cfg.validate().map_err(ApiError::invalid_config)?;
    if cfg.turn_chance_sampling {
        return Err(ApiError::invalid_config(
            "turn_chance_sampling is not implemented; FeltPrep refuses to silently approximate",
        ));
    }
    if cfg.max_iterations > max_iterations {
        return Err(ApiError::invalid_config(format!(
            "max_iterations {} exceeds this server's cap of {max_iterations}",
            cfg.max_iterations
        )));
    }
    Ok(())
}

/// Builds the tree to measure it, off the async runtime and behind the preflight gate.
async fn measure(state: &AppState, cfg: SolveConfig) -> ApiResult<TreeStats> {
    let _permit = state.preflight_gate().acquire().await.map_err(|e| ApiError::internal("preflight gate", e))?;
    tokio::task::spawn_blocking(move || tree_stats(&cfg))
        .await
        .map_err(|e| ApiError::internal("preflight task", e))?
        .map_err(ApiError::invalid_config)
}

fn default_report_every(cfg: &SolveConfig) -> u64 {
    match cfg.board_cards().map(|b| b.len()) {
        Ok(3) => 25,
        _ => 10,
    }
}

fn check_report_every(v: u64, max_iterations: u64) -> ApiResult<u64> {
    if v == 0 || v > max_iterations {
        return Err(ApiError::invalid_config(format!("report_every must be between 1 and {max_iterations}")));
    }
    Ok(v)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreflightRequest {
    pub config: SolveConfig,
    #[serde(default)]
    pub storage: Option<Storage>,
}

/// `POST /api/v1/preflight`: exact node counts and memory before anything is allocated.
pub async fn preflight(
    State(state): State<AppState>,
    _caller: Entitled,
    ApiJson(req): ApiJson<PreflightRequest>,
) -> ApiResult<Json<Value>> {
    check_config(&req.config, state.config().max_iterations)?;
    let street = req.config.starting_street().map(crate::jobs::street_name).map_err(ApiError::invalid_config)?;
    let storage = req.storage.unwrap_or(Storage::F32);
    let stats = measure(&state, req.config.clone()).await?;
    let budget = state.config().max_solve_mem_bytes;
    let need_f32 = admission_bytes(&stats, Storage::F32, false);
    let need_i16 = admission_bytes(&stats, Storage::I16, false);
    let need = if storage == Storage::F32 { need_f32 } else { need_i16 };
    let (verdict, message) = if need <= budget {
        ("fits", format!("fits: about {} MiB of the {} MiB budget", need.div_ceil(1 << 20), budget >> 20))
    } else if need_i16 <= budget {
        ("fits_i16_only", format!("too large in {} storage; fits with i16 storage", storage.as_str()))
    } else {
        ("too_large", "too large for this server; reduce bet sizings or ranges".to_string())
    };
    Ok(Json(json!({
        "street": street,
        "metric": metric_for(&req.config),
        "payoff_unit": payoff_unit_for(&req.config),
        "storage": storage,
        "stats": stats,
        "admission_bytes": need,
        "admission_bytes_f32": need_f32,
        "admission_bytes_i16": need_i16,
        "memory_budget_bytes": budget,
        "fits": need <= budget,
        "verdict": verdict,
        "message": message,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolveRequest {
    pub config: SolveConfig,
    #[serde(default)]
    pub storage: Option<Storage>,
    #[serde(default)]
    pub report_every: Option<u64>,
    #[serde(default)]
    pub parent_solution_id: Option<Uuid>,
    #[serde(default)]
    pub title: Option<String>,
}

fn accepted(view: JobView) -> Response {
    let mut resp = (StatusCode::ACCEPTED, Json(&view)).into_response();
    if let Ok(v) = HeaderValue::from_str(&format!("/api/v1/solves/{}", view.id)) {
        resp.headers_mut().insert(header::LOCATION, v);
    }
    resp
}

/// `POST /api/v1/solves`: preflight, then queue the solve (`202`).
pub async fn create(
    State(state): State<AppState>,
    caller: Entitled,
    ApiJson(req): ApiJson<SolveRequest>,
) -> ApiResult<Response> {
    let max_it = state.config().max_iterations;
    check_config(&req.config, max_it)?;
    let custom_title = match req.title {
        Some(raw) if !raw.trim().is_empty() => Some(crate::store::validate_title(&raw)?),
        _ => None,
    };
    let parent_solution_id = match req.parent_solution_id {
        Some(pid) => {
            let viewer = crate::auth::Viewer { user_id: caller.user_id, can_read_unowned: caller.user_id.is_none() };
            let parent = crate::store::get_accessible(state.db(), &pid.to_string(), viewer).await?;
            Some(parent.id)
        }
        None => None,
    };
    let report_every =
        check_report_every(req.report_every.unwrap_or_else(|| default_report_every(&req.config)), max_it)?;
    let storage = req.storage.unwrap_or(Storage::F32);
    let stats = measure(&state, req.config.clone()).await?;
    let est = admission_bytes(&stats, storage, false);
    let quota_bytes = caller.effective_quota_bytes(state.config().user_storage_bytes);
    if est <= state.config().max_solve_mem_bytes {
        crate::store::ensure_quota_room(state.db(), &state.config().data_dir, caller.user_id, 1, quota_bytes).await?;
    }
    let job = state
        .jobs()
        .submit(NewJob {
            owner: caller.user_id,
            user_quota_bytes: quota_bytes,
            kind: JobKind::Solve,
            parent_solution_id,
            title: custom_title,
            iterations_budget: req.config.max_iterations,
            config: req.config,
            storage,
            report_every,
            estimated_bytes: est,
        })
        .await?;
    Ok(accepted(job.view()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeRequest {
    /// Iterations to add (default: the original `max_iterations`, capped by the server).
    #[serde(default)]
    pub additional_iterations: Option<u64>,
    /// New, usually tighter, stopping target in percent of pot.
    #[serde(default)]
    pub target_exploitability: Option<f64>,
    #[serde(default)]
    pub report_every: Option<u64>,
}

#[derive(sqlx::FromRow)]
struct JobRow {
    id: Uuid,
    kind: String,
    parent_solution_id: Option<Uuid>,
    status: String,
    street: String,
    board: String,
    storage_mode: String,
    config: Value,
    estimated_bytes: i64,
    iterations: i64,
    exploitability_pct: Option<f32>,
    result_solution_id: Option<Uuid>,
    error: Option<String>,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
}

/// `SELECT <every JobRow column> FROM solve_jobs <tail>` as one literal (sqlx 0.9
/// accepts only literal SQL strings).
macro_rules! select_jobs {
    ($tail:literal) => {
        concat!(
            "SELECT id, kind, parent_solution_id, status, street, board, storage_mode, config, \
             estimated_bytes, iterations, exploitability_pct, result_solution_id, error, created_at, started_at, \
             finished_at FROM solve_jobs ",
            $tail
        )
    };
}

fn storage_of(s: &str) -> Storage {
    if s == "i16" {
        Storage::I16
    } else {
        Storage::F32
    }
}

/// A job view rebuilt from its row once the job has left memory. The progress curve
/// is not persisted; the measured final figures are.
fn view_from_row(r: JobRow) -> JobView {
    let cfg: Option<SolveConfig> = serde_json::from_value(r.config).ok();
    let status = JobStatus::parse(&r.status).unwrap_or(JobStatus::Failed);
    JobView {
        id: r.id,
        kind: if r.kind == "resume" { "resume" } else { "solve" },
        status,
        street: r.street,
        board: r.board,
        storage: storage_of(&r.storage_mode),
        payoff_unit: cfg.as_ref().map(payoff_unit_for).unwrap_or("chips"),
        metric: cfg.as_ref().map(metric_for).unwrap_or("exploitability"),
        estimated_bytes: r.estimated_bytes.max(0) as u64,
        queue_position: None,
        parent_solution_id: r.parent_solution_id,
        created_at: r.created_at,
        started_at: r.started_at,
        finished_at: r.finished_at,
        latest: None,
        progress: Vec::new(),
        result: r.result_solution_id.map(|solution_id| ResultView {
            solution_id,
            iterations: r.iterations.max(0) as u64,
            exploitability_chips: f32::NAN,
            exploitability_pct_of_pot: r.exploitability_pct.unwrap_or(f32::NAN),
            gain: [f32::NAN; 2],
            root_evs: [f32::NAN; 2],
            wall_seconds: f64::NAN,
            reached_target: cfg
                .as_ref()
                .zip(r.exploitability_pct)
                .is_some_and(|(c, pct)| (pct as f64) <= c.target_exploitability),
            file_bytes: 0,
        }),
        error: r.error,
        events_url: format!("/api/v1/solves/{}/events", r.id),
    }
}

async fn load_row(state: &AppState, id: Uuid, owner: Option<Uuid>) -> ApiResult<Option<JobRow>> {
    sqlx::query_as::<_, JobRow>(select_jobs!("WHERE id = $1 AND user_id IS NOT DISTINCT FROM $2"))
        .bind(id)
        .bind(owner)
        .fetch_optional(state.db())
        .await
        .map_err(ApiError::db)
}

/// `GET /api/v1/solves/{id}`.
pub async fn get(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<Json<JobView>> {
    if let Some(job) = state.jobs().get(id, caller.user_id) {
        return Ok(Json(job.view()));
    }
    match load_row(&state, id, caller.user_id).await? {
        Some(row) => Ok(Json(view_from_row(row))),
        None => Err(ApiError::not_found("solve")),
    }
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub limit: Option<i64>,
}

/// `GET /api/v1/solves`: the caller's most recent jobs, newest first (no curves).
pub async fn list(
    State(state): State<AppState>,
    caller: Entitled,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let rows = sqlx::query_as::<_, JobRow>(select_jobs!(
        "WHERE user_id IS NOT DISTINCT FROM $1 ORDER BY created_at DESC LIMIT $2"
    ))
    .bind(caller.user_id)
    .bind(limit)
    .fetch_all(state.db())
    .await
    .map_err(ApiError::db)?;
    let items: Vec<JobView> = rows
        .into_iter()
        .map(|r| match state.jobs().get(r.id, caller.user_id) {
            Some(job) => {
                let mut v = job.view();
                v.progress.clear();
                v
            }
            None => view_from_row(r),
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

/// `POST /api/v1/solves/{id}/cancel`: `202` with the job's state. Cancelling a
/// finished job is a no-op that returns its final state.
pub async fn cancel(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<Response> {
    if let Some(job) = state.jobs().get(id, caller.user_id) {
        if !job.status().is_terminal() {
            state.jobs().cancel(&job).await?;
        }
        return Ok((StatusCode::ACCEPTED, Json(job.view())).into_response());
    }
    match load_row(&state, id, caller.user_id).await? {
        Some(row) => Ok((StatusCode::ACCEPTED, Json(view_from_row(row))).into_response()),
        None => Err(ApiError::not_found("solve")),
    }
}

/// `POST /api/v1/solutions/{id}/resume`: "Solve Deeper" from a finished solution's
/// checkpoint, as a new job that writes a new solution.
pub async fn resume(
    State(state): State<AppState>,
    caller: Entitled,
    Path(solution_id): Path<Uuid>,
    ApiJson(req): ApiJson<ResumeRequest>,
) -> ApiResult<Response> {
    // Check `solutions` first so deleted solutions return 404 and pruned/featured
    // solutions without checkpoints return 409 `checkpoint_unavailable`.
    let viewer = crate::auth::Viewer { user_id: caller.user_id, can_read_unowned: caller.user_id.is_none() };
    let sol_row = crate::store::get_accessible(state.db(), &solution_id.to_string(), viewer).await?;

    let ckpt = state.jobs().checkpoints_dir().join(format!("{solution_id}.fpckpt"));
    if sol_row.is_featured || sol_row.checkpoint_bytes <= 0 || !tokio::fs::try_exists(&ckpt).await.unwrap_or(false) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "checkpoint_unavailable",
            "this solution has no warm-start checkpoint; start a new solve instead",
        ));
    }
    let _ = crate::store::touch_checkpoint(state.db(), solution_id).await;

    let job_row =
        sqlx::query_as::<_, JobRow>(select_jobs!("WHERE result_solution_id = $1 AND user_id IS NOT DISTINCT FROM $2"))
            .bind(solution_id)
            .bind(caller.user_id)
            .fetch_optional(state.db())
            .await
            .map_err(ApiError::db)?;

    let mut cfg: SolveConfig = match job_row {
        Some(row) => serde_json::from_value(row.config).map_err(|e| ApiError::internal("stored config", e))?,
        None => {
            let view = state.cache().get_or_load(solution_id).await?;
            view.solution().config.clone()
        }
    };
    let max_it = state.config().max_iterations;
    let additional = req.additional_iterations.unwrap_or(cfg.max_iterations.min(max_it));
    if additional == 0 || additional > max_it {
        return Err(ApiError::invalid_config(format!("additional_iterations must be between 1 and {max_it}")));
    }
    if let Some(t) = req.target_exploitability {
        if !t.is_finite() || t < 0.0 {
            return Err(ApiError::invalid_config("target_exploitability must be a non-negative percent"));
        }
        cfg.target_exploitability = t;
    }
    cfg.max_iterations = (sol_row.iterations.max(0) as u64).saturating_add(additional);
    let report_every = check_report_every(req.report_every.unwrap_or_else(|| default_report_every(&cfg)), max_it)?;
    let storage = storage_of(&sol_row.storage_mode);
    let stats = measure(&state, cfg.clone()).await?;
    let est = admission_bytes(&stats, storage, true);
    let quota_bytes = caller.effective_quota_bytes(state.config().user_storage_bytes);
    if est <= state.config().max_solve_mem_bytes {
        crate::store::ensure_quota_room(state.db(), &state.config().data_dir, caller.user_id, 1, quota_bytes).await?;
    }
    let job = state
        .jobs()
        .submit(NewJob {
            owner: caller.user_id,
            user_quota_bytes: quota_bytes,
            kind: JobKind::Resume { parent: solution_id },
            parent_solution_id: Some(solution_id),
            title: None,
            config: cfg,
            storage,
            report_every,
            iterations_budget: additional,
            estimated_bytes: est,
        })
        .await?;
    Ok(accepted(job.view()))
}

enum SseState {
    Snapshot(Box<JobView>, Option<broadcast::Receiver<JobEvent>>),
    Live(broadcast::Receiver<JobEvent>),
    Done,
}

fn event(name: &str, data: &impl serde::Serialize) -> Event {
    Event::default().event(name).json_data(data).unwrap_or_else(|_| Event::default().event(name))
}

/// `GET /api/v1/solves/{id}/events`: a `snapshot` event with the full current state
/// (including the progress curve so far), then live `queued` / `started` / `progress`
/// events until one terminal `completed` / `cancelled` / `failed` event, with
/// keepalive comments in between. Ends cleanly on server shutdown.
pub async fn events(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<Response> {
    let initial = match state.jobs().get(id, caller.user_id) {
        Some(job) => subscribe(&job),
        None => match load_row(&state, id, caller.user_id).await? {
            Some(row) => SseState::Snapshot(Box::new(view_from_row(row)), None),
            None => return Err(ApiError::not_found("solve")),
        },
    };
    let shutdown = state.shutdown_signal();
    let keepalive = Duration::from_secs(state.config().sse_keepalive_secs);
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok((headers, Sse::new(sse_stream(initial, shutdown)).keep_alive(KeepAlive::new().interval(keepalive)))
        .into_response())
}

fn subscribe(job: &Arc<Job>) -> SseState {
    let (view, rx) = job.subscribe();
    SseState::Snapshot(Box::new(view), Some(rx))
}

fn sse_stream(
    initial: SseState,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((initial, shutdown), |(st, mut shutdown)| async move {
        match st {
            SseState::Snapshot(view, rx) => {
                let ev = event("snapshot", &*view);
                let next = match rx {
                    Some(rx) if !view.status.is_terminal() => SseState::Live(rx),
                    _ => SseState::Done,
                };
                Some((Ok(ev), (next, shutdown)))
            }
            SseState::Live(mut rx) => loop {
                if *shutdown.borrow() {
                    return None;
                }
                tokio::select! {
                    r = rx.recv() => match r {
                        Ok(ev) => {
                            let next = if ev.is_terminal() { SseState::Done } else { SseState::Live(rx) };
                            return Some((Ok(event(ev.name(), &ev)), (next, shutdown)));
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return None,
                    },
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            return None;
                        }
                    }
                }
            },
            SseState::Done => None,
        }
    })
}
