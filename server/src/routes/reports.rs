//! Aggregate Flop Reports HTTP & SSE endpoints (`P4.1`).

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use engine::config::SolveConfig;
use engine::nlhe::NlheGame;
use engine::query::{resolve_line, tree_stats, TreeStats};
use engine::report::{
    aggregate_flop_reports, discover_flop_lines, AggregateFlopInput, AggregateReportView, FlopReportMetrics,
    DEFAULT_MAX_REPORT_LINES,
};
use engine::subsets::{all_subset_metas, canonical_subset, canonicalize_custom_flops, SubsetId, WeightedFlop};
use futures_util::stream::{self, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::auth::Entitled;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::jobs::{admission_bytes, Storage};
use crate::reports::{
    estimate_flop_seconds, metric_name_for, NewReport, ReportEvent, ReportFlopStatus, ReportFlopSummary, ReportStatus,
    ReportSummary,
};
use crate::routes::solves::check_config;
use crate::state::AppState;
use crate::store::{validate_notes, validate_title};

/// Maximum number of explicit shared lines a single report may track.
const MAX_REPORT_LINES: usize = 48;

#[derive(Deserialize)]
pub struct SubsetsQuery {
    #[serde(default)]
    pub include_flops: Option<bool>,
}

/// `GET /api/v1/reports/subsets`: canonical weighted flop subset catalog (`25`/`47`/`95`/`184`/`1755`).
pub async fn subsets(Query(q): Query<SubsetsQuery>) -> ApiResult<Json<Value>> {
    let include_flops = q.include_flops.unwrap_or(false);
    let metas = all_subset_metas();
    if !include_flops {
        return Ok(Json(json!({ "subsets": metas })));
    }
    let items: Vec<Value> = metas
        .into_iter()
        .map(|meta| {
            let flops = SubsetId::parse(meta.id).map(canonical_subset).unwrap_or_default();
            json!({
                "meta": meta,
                "flops": flops,
            })
        })
        .collect();
    Ok(Json(json!({ "subsets": items })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportPreflightRequest {
    pub config: SolveConfig,
    /// `"25"`, `"47"`, `"95"`, `"184"`, `"1755"`, or `"custom"`.
    pub subset: String,
    #[serde(default)]
    pub custom_flops: Option<Vec<String>>,
    #[serde(default)]
    pub storage: Option<Storage>,
    #[serde(default)]
    pub save_solutions: Option<bool>,
    #[serde(default)]
    pub lines: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateReportRequest {
    pub config: SolveConfig,
    /// `"25"`, `"47"`, `"95"`, `"184"`, `"1755"`, or `"custom"`.
    pub subset: String,
    #[serde(default)]
    pub custom_flops: Option<Vec<String>>,
    #[serde(default)]
    pub storage: Option<Storage>,
    #[serde(default)]
    pub save_solutions: Option<bool>,
    #[serde(default)]
    pub lines: Option<Vec<String>>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

fn resolve_subset(subset: &str, custom_flops: Option<&[String]>) -> ApiResult<(String, Vec<WeightedFlop>)> {
    let trimmed = subset.trim().to_ascii_lowercase();
    if trimmed == "custom" {
        let boards = custom_flops
            .ok_or_else(|| ApiError::invalid_config("custom_flops is required when subset is \"custom\""))?;
        let flops = canonicalize_custom_flops(boards).map_err(ApiError::invalid_config)?;
        return Ok(("custom".to_string(), flops));
    }
    if custom_flops.is_some_and(|v| !v.is_empty()) {
        return Err(ApiError::invalid_config("custom_flops is only allowed when subset is \"custom\""));
    }
    let id = SubsetId::parse(&trimmed)
        .ok_or_else(|| ApiError::invalid_config("subset must be one of 25, 47, 95, 184, 1755, or custom"))?;
    Ok((id.as_str().to_string(), canonical_subset(id)))
}

fn prepare_report_template_config(
    cfg: &SolveConfig,
    sample_board: &str,
    max_iterations: u64,
) -> ApiResult<SolveConfig> {
    if !cfg.locks.is_empty() {
        return Err(ApiError::invalid_config(
            "board-specific node locks are not supported on multi-flop aggregate reports",
        ));
    }
    let mut normalized = cfg.clone();
    normalized.board = sample_board.to_string();
    check_config(&normalized, max_iterations)?;
    Ok(normalized)
}

struct ReportPreflightSummary {
    stats: TreeStats,
    admission_bytes_f32: u64,
    admission_bytes_i16: u64,
    admission_bytes: u64,
    estimated_seconds_per_flop: f64,
    estimated_total_seconds: f64,
    estimated_disk_bytes: u64,
    available_lines: Vec<String>,
    resolved_lines: Vec<String>,
}

async fn run_report_preflight(
    state: &AppState,
    template_cfg: SolveConfig,
    flops: &[WeightedFlop],
    storage: Storage,
    save_solutions: bool,
    requested_lines: Option<Vec<String>>,
) -> ApiResult<ReportPreflightSummary> {
    // Sample up to 3 representative flops (first, median, lowest high-card unpaired) to catch
    // worst-case live combo counts without building all 1,755 trees during preflight.
    let mut sample_indices = vec![0usize];
    if flops.len() > 2 {
        sample_indices.push(flops.len() / 2);
    }
    if flops.len() > 1 {
        let lowest_idx = flops
            .iter()
            .enumerate()
            .min_by_key(|(_, wf)| {
                (wf.texture.pairing != engine::subsets::PairingTexture::Unpaired, wf.texture.high_card_rank)
            })
            .map(|(i, _)| i)
            .unwrap_or(flops.len() - 1);
        if !sample_indices.contains(&lowest_idx) {
            sample_indices.push(lowest_idx);
        }
    }
    let sample_boards: Vec<String> = sample_indices.into_iter().map(|i| flops[i].board.clone()).collect();
    let total_flops = flops.len();
    let threads = state.config().threads;

    let _permit = state.preflight_gate().acquire().await.map_err(|e| ApiError::internal("preflight gate", e))?;
    let outcome = tokio::task::spawn_blocking(move || -> Result<ReportPreflightSummary, String> {
        let mut worst_stats: Option<TreeStats> = None;
        let mut worst_f32 = 0u64;
        let mut worst_i16 = 0u64;
        let mut available_lines = Vec::new();
        let mut resolved_lines = Vec::new();

        for (idx, board) in sample_boards.iter().enumerate() {
            let mut c = template_cfg.clone();
            c.board = board.clone();
            let st = tree_stats(&c)?;
            let f32_b = admission_bytes(&st, Storage::F32, false);
            let i16_b = admission_bytes(&st, Storage::I16, false);

            if idx == 0 {
                let game = NlheGame::new(&c)?;
                let tree = game.tree();
                available_lines = discover_flop_lines(tree, DEFAULT_MAX_REPORT_LINES);
                resolved_lines = match &requested_lines {
                    Some(req) if !req.is_empty() => {
                        if req.len() > MAX_REPORT_LINES {
                            return Err(format!("at most {MAX_REPORT_LINES} lines may be tracked per report"));
                        }
                        let mut out = vec![String::new()];
                        for l in req {
                            let trimmed = l.trim();
                            let node_id = resolve_line(tree, Some(trimmed))
                                .map_err(|e| format!("invalid report line \"{trimmed}\": {e}"))?;
                            if tree.node(node_id).street != engine::tree::Street::Flop {
                                return Err(format!(
                                    "report line \"{trimmed}\" leaves the flop street; only shared flop-street decision nodes are supported"
                                ));
                            }
                            if !matches!(tree.node(node_id).kind, engine::tree::NodeKind::Decision { .. }) {
                                return Err(format!("report line \"{trimmed}\" does not land on a decision node"));
                            }
                            if !out.iter().any(|existing| existing == trimmed) {
                                out.push(trimmed.to_string());
                            }
                        }
                        out
                    }
                    _ => available_lines.clone(),
                };
            }

            if f32_b >= worst_f32 {
                worst_f32 = f32_b;
                worst_i16 = i16_b;
                worst_stats = Some(st);
            }
        }

        let stats = worst_stats.ok_or_else(|| "empty flop subset".to_string())?;
        // Add 3% headroom for slight combo-count variance across non-sampled flops.
        let pad = |b: u64| b.saturating_add(b / 33);
        let admission_bytes_f32 = pad(worst_f32);
        let admission_bytes_i16 = pad(worst_i16);
        let admission = if storage == Storage::F32 { admission_bytes_f32 } else { admission_bytes_i16 };

        let est_per_flop =
            estimate_flop_seconds(stats.strategy_entries, template_cfg.max_iterations, template_cfg.target_exploitability, threads);
        let est_total = est_per_flop * total_flops as f64;
        // `.fpsol` typically compresses to ~25-35% of raw f32 strategy bytes.
        let est_disk = if save_solutions {
            ((stats.solution_strategy_bytes as u64).saturating_mul(total_flops as u64) / 3).max(4096 * total_flops as u64)
        } else {
            0
        };

        Ok(ReportPreflightSummary {
            stats,
            admission_bytes_f32,
            admission_bytes_i16,
            admission_bytes: admission,
            estimated_seconds_per_flop: est_per_flop,
            estimated_total_seconds: est_total,
            estimated_disk_bytes: est_disk,
            available_lines,
            resolved_lines,
        })
    })
    .await
    .map_err(|e| ApiError::internal("report preflight task", e))?
    .map_err(ApiError::invalid_config)?;

    Ok(outcome)
}

/// `POST /api/v1/reports/preflight`: exact per-flop memory budget, estimated total time, and shared flop lines.
pub async fn preflight(
    State(state): State<AppState>,
    _caller: Entitled,
    ApiJson(req): ApiJson<ReportPreflightRequest>,
) -> ApiResult<Json<Value>> {
    let (subset_id, flops) = resolve_subset(&req.subset, req.custom_flops.as_deref())?;
    let template = prepare_report_template_config(&req.config, &flops[0].board, state.config().max_iterations)?;
    let storage = req.storage.unwrap_or(Storage::F32);
    let save_solutions = req.save_solutions.unwrap_or(false);

    let summary = run_report_preflight(&state, template.clone(), &flops, storage, save_solutions, req.lines).await?;
    let budget = state.config().max_solve_mem_bytes;
    let fits = summary.admission_bytes <= budget;
    let (verdict, message) = if fits {
        (
            "fits",
            format!(
                "fits: about {} MiB per flop of the {} MiB budget across {} flops",
                summary.admission_bytes.div_ceil(1 << 20),
                budget >> 20,
                flops.len()
            ),
        )
    } else if summary.admission_bytes_i16 <= budget {
        ("fits_i16_only", format!("too large in {} storage; fits with i16 storage", storage.as_str()))
    } else {
        ("too_large", "too large for this server; reduce bet sizings or ranges".to_string())
    };

    Ok(Json(json!({
        "subset": subset_id,
        "total_flops": flops.len(),
        "total_weight": flops.iter().map(|f| f.weight).sum::<f64>(),
        "metric": metric_name_for(&template),
        "payoff_unit": crate::jobs::payoff_unit_for(&template),
        "storage": storage,
        "save_solutions": save_solutions,
        "stats": summary.stats,
        "admission_bytes": summary.admission_bytes,
        "admission_bytes_f32": summary.admission_bytes_f32,
        "admission_bytes_i16": summary.admission_bytes_i16,
        "memory_budget_bytes": budget,
        "fits": fits,
        "verdict": verdict,
        "message": message,
        "estimated_seconds_per_flop": summary.estimated_seconds_per_flop,
        "estimated_total_seconds": summary.estimated_total_seconds,
        "estimated_disk_bytes": summary.estimated_disk_bytes,
        "available_lines": summary.available_lines,
        "lines": summary.resolved_lines,
    })))
}

/// `POST /api/v1/reports`: preflight, persist `reports` + `report_flops`, and enqueue sequential solving (`202`).
pub async fn create(
    State(state): State<AppState>,
    caller: Entitled,
    ApiJson(req): ApiJson<CreateReportRequest>,
) -> ApiResult<Response> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let (subset_id, flops) = resolve_subset(&req.subset, req.custom_flops.as_deref())?;
    let template = prepare_report_template_config(&req.config, &flops[0].board, state.config().max_iterations)?;
    let storage = req.storage.unwrap_or(Storage::F32);
    let save_solutions = req.save_solutions.unwrap_or(false);

    let title = match req.title {
        Some(t) if !t.trim().is_empty() => validate_title(&t)?,
        _ => format!("Aggregate Report · {} Flops", flops.len()),
    };
    let notes = match req.notes {
        Some(n) => validate_notes(&n)?,
        None => String::new(),
    };

    let summary = run_report_preflight(&state, template.clone(), &flops, storage, save_solutions, req.lines).await?;
    let budget = state.config().max_solve_mem_bytes;
    if summary.admission_bytes > budget {
        return Err(crate::jobs::memory_error(summary.admission_bytes, budget));
    }
    if save_solutions {
        let quota = caller.effective_quota_bytes(state.config().user_storage_bytes);
        crate::store::ensure_quota_room(
            state.db(),
            &state.config().data_dir,
            caller.user_id,
            summary.estimated_disk_bytes,
            quota,
        )
        .await?;
    }

    let report = state
        .reports()
        .create(NewReport {
            owner: caller.user_id,
            title,
            notes,
            subset_id,
            storage,
            save_solutions,
            config: template,
            lines: summary.resolved_lines,
            flops,
            estimated_flop_bytes: summary.admission_bytes,
            estimated_total_secs: summary.estimated_total_seconds,
        })
        .await?;

    let mut resp = (StatusCode::ACCEPTED, Json(&report)).into_response();
    if let Ok(v) = HeaderValue::from_str(&format!("/api/v1/reports/{}", report.id)) {
        resp.headers_mut().insert(header::LOCATION, v);
    }
    Ok(resp)
}

#[derive(Deserialize)]
pub struct ListReportsQuery {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

/// `GET /api/v1/reports`: paginated list of the caller's aggregate flop reports.
pub async fn list(
    State(state): State<AppState>,
    caller: Entitled,
    Query(q): Query<ListReportsQuery>,
) -> ApiResult<Json<Value>> {
    let status = q.status.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    if let Some(ref st) = status {
        if ReportStatus::parse(st).is_none() {
            return Err(ApiError::invalid_config(
                "status filter must be queued, running, paused, completed, cancelled, or failed",
            ));
        }
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let offset = q.offset.unwrap_or(0).max(0);
    let (rows, total) = state.reports().list_rows(caller.user_id, status.as_deref(), limit, offset).await?;
    let items: Vec<ReportSummary> =
        rows.into_iter().map(|r| r.to_summary(state.reports().live_progress(r.id))).collect();
    Ok(Json(json!({
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
    })))
}

#[derive(Serialize)]
pub struct ReportDetail {
    #[serde(flatten)]
    pub summary: ReportSummary,
    pub config: Value,
    pub flops: Vec<ReportFlopSummary>,
}

/// `GET /api/v1/reports/{id}`: full report metadata, base config, and per-flop status rows.
pub async fn get(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ReportDetail>> {
    let row = state.reports().get_row(id, caller.user_id).await?;
    let flop_rows = state.reports().list_flops(id).await?;
    let summary = row.to_summary(state.reports().live_progress(id));
    let flops: Vec<ReportFlopSummary> = flop_rows.iter().map(|f| f.to_summary()).collect();
    Ok(Json(ReportDetail { summary, config: row.config, flops }))
}

#[derive(Deserialize)]
pub struct AggregateQuery {
    #[serde(default)]
    pub line: Option<String>,
}

/// `GET /api/v1/reports/{id}/aggregate?line=...`: weighted multi-flop aggregate strategy,
/// EV, equity, EQR, per-flop table, texture/high-card groups, and 169-grid hand-class averages.
pub async fn aggregate(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
    Query(q): Query<AggregateQuery>,
) -> ApiResult<Json<AggregateReportView>> {
    let _row = state.reports().get_row(id, caller.user_id).await?;
    let flop_rows = state.reports().list_flops(id).await?;
    let total_subset_weight: f64 = flop_rows.iter().map(|f| f.weight).sum();

    let mut inputs = Vec::new();
    for f in &flop_rows {
        if ReportFlopStatus::parse(&f.status) != Some(ReportFlopStatus::Completed) {
            continue;
        }
        let Some(ref raw_metrics) = f.metrics else { continue };
        let metrics: FlopReportMetrics =
            serde_json::from_value(raw_metrics.clone()).map_err(|e| ApiError::internal("parse flop metrics", e))?;
        inputs.push(AggregateFlopInput {
            flop_index: f.flop_index.max(0) as usize,
            board: f.board.clone(),
            weight: f.weight,
            texture: f.texture(),
            solution_id: f.solution_id.map(|u| u.to_string()),
            wall_seconds: f.wall_seconds,
            metrics,
        });
    }

    if inputs.is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "no_completed_flops",
            "no flops have completed in this report yet",
        ));
    }

    let line = q.line.unwrap_or_default();
    let agg = tokio::task::spawn_blocking(move || aggregate_flop_reports(&inputs, &line, total_subset_weight))
        .await
        .map_err(|e| ApiError::internal("aggregate report task", e))?
        .map_err(ApiError::invalid_config)?;
    Ok(Json(agg))
}

fn sse_event(ev: &ReportEvent) -> Event {
    let data = serde_json::to_string(ev).unwrap_or_else(|_| "{}".to_string());
    Event::default().event(ev.name()).data(data)
}

/// `GET /api/v1/reports/{id}/events`: live SSE stream with immediate snapshot and progress updates.
pub async fn events(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<Response> {
    let row = state.reports().get_row(id, caller.user_id).await?;
    let rx = state.reports().subscribe(id);
    let status = ReportStatus::parse(&row.status).unwrap_or(ReportStatus::Failed);
    let live = state.reports().live_progress(id);
    let snapshot = ReportEvent::Snapshot {
        status,
        completed_flops: row.completed_flops.max(0) as usize,
        failed_flops: row.failed_flops.max(0) as usize,
        total_flops: row.total_flops.max(1) as usize,
        elapsed_ms: row.elapsed_ms,
        live,
    };

    let keepalive = KeepAlive::new().interval(Duration::from_secs(state.config().sse_keepalive_secs)).text("keepalive");
    let shutdown = state.shutdown_signal();

    let stream = make_sse_stream(snapshot, status.is_terminal(), rx, shutdown);
    let mut resp = Sse::new(stream).keep_alive(keepalive).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok(resp)
}

fn make_sse_stream(
    snapshot: ReportEvent,
    already_terminal: bool,
    rx: broadcast::Receiver<ReportEvent>,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let first = stream::once(async move { Ok::<Event, Infallible>(sse_event(&snapshot)) });
    let tail = stream::unfold((rx, shutdown, already_terminal), |(mut rx, mut shutdown, done)| async move {
        if done || *shutdown.borrow() {
            return None;
        }
        loop {
            tokio::select! {
                _ = shutdown.changed() => return None,
                msg = rx.recv() => match msg {
                    Ok(ev) => {
                        let stop = ev.is_terminal();
                        return Some((Ok(sse_event(&ev)), (rx, shutdown, stop)));
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        }
    });
    futures_util::StreamExt::chain(first, tail)
}

/// `POST /api/v1/reports/{id}/pause`: pause a queued or running report without losing completed flops.
pub async fn pause(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ReportSummary>> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let summary = state.reports().pause(id, caller.user_id).await?;
    Ok(Json(summary))
}

/// `POST /api/v1/reports/{id}/resume`: resume a paused or failed report from the first pending flop.
pub async fn resume(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ReportSummary>> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let summary = state.reports().resume(id, caller.user_id).await?;
    Ok(Json(summary))
}

/// `POST /api/v1/reports/{id}/cancel`: cancel an active or paused report cleanly.
pub async fn cancel(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ReportSummary>> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let summary = state.reports().cancel(id, caller.user_id).await?;
    Ok(Json(summary))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchReportRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

/// `PATCH /api/v1/reports/{id}`: rename or update notes on an owned report.
pub async fn patch(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
    ApiJson(req): ApiJson<PatchReportRequest>,
) -> ApiResult<Json<ReportSummary>> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let summary = state.reports().update_metadata(id, caller.user_id, req.title, req.notes).await?;
    Ok(Json(summary))
}

/// `DELETE /api/v1/reports/{id}`: cancel if active and delete an owned report.
pub async fn delete(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    state.reports().delete(id, caller.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
