//! Solution library, warm LRU inspection, and `.fpsol` / CLI JSON export & import routes.

use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use engine::binary::{is_fpsol_magic, DEFAULT_MAX_UNCOMPRESSED_BYTES};
use engine::cards;
use engine::config::{NodeLock, SolveConfig};
use engine::fit::LockSpreadMode;
use engine::query::{
    BlockerImpactView, DrillFilter, DrillSpotView, LockFitResult, MaxExploitReport, NodeAnalysisView, NodeSnapshot,
    ResolvedLineView, RunoutMatrix, SolutionMetaView, SolutionView,
};
use engine::range::{self, NUM_COMBOS};
use engine::solution::Solution;
use engine::tree::NodeKind;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{Entitled, Viewer};
use crate::error::{ApiError, ApiResult};
use crate::extract::{ApiBytes, ApiJson};
use crate::jobs::{street_name, write_atomic, Storage};
use crate::state::AppState;
use crate::store::{
    self, default_title, normalize_tags, validate_notes, validate_title, ListFilter, NewSolutionRecord, SolutionSummary,
};

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub street: Option<String>,
    #[serde(default)]
    pub board: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub payoff_unit: Option<String>,
    #[serde(default)]
    pub featured: Option<bool>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// `GET /api/v1/solutions`: paginated library scoped to the current user plus featured examples.
pub async fn list(State(state): State<AppState>, viewer: Viewer, Query(q): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let street = non_empty(q.street).map(|s| s.to_ascii_lowercase());
    if let Some(ref s) = street {
        if !matches!(s.as_str(), "flop" | "turn" | "river") {
            return Err(ApiError::invalid_config("street filter must be flop, turn, or river"));
        }
    }
    let payoff_unit = non_empty(q.payoff_unit).map(|s| s.to_ascii_lowercase());
    if let Some(ref u) = payoff_unit {
        if !matches!(u.as_str(), "chips" | "cste") {
            return Err(ApiError::invalid_config("payoff_unit filter must be chips or cste"));
        }
    }
    let filter = ListFilter {
        street,
        board: non_empty(q.board),
        tag: non_empty(q.tag).map(|t| t.to_ascii_lowercase()),
        q: non_empty(q.q),
        payoff_unit,
        featured: q.featured,
        limit: q.limit.unwrap_or(20).clamp(1, 100),
        offset: q.offset.unwrap_or(0).max(0),
    };
    let (items, total) = store::list_solutions(state.db(), viewer, &filter).await?;
    Ok(Json(json!({
        "items": items,
        "total": total,
        "limit": filter.limit,
        "offset": filter.offset,
    })))
}

/// `GET /api/v1/solutions/featured`: public list of bundled pre-solved examples (zero auth).
pub async fn featured(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let items = store::list_featured(state.db()).await?;
    let default = items.first().cloned();
    Ok(Json(json!({
        "items": items,
        "default": default,
    })))
}

#[derive(Serialize)]
pub struct SolutionDetail {
    #[serde(flatten)]
    pub summary: SolutionSummary,
    pub meta: SolutionMetaView,
    pub config: SolveConfig,
}

/// `GET /api/v1/solutions/{id}`: full solution metadata, root EVs, config, and cache warm-up.
pub async fn get(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(id_or_slug): Path<String>,
) -> ApiResult<Json<SolutionDetail>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    let meta = view.meta();
    let config = view.solution().config.clone();
    Ok(Json(SolutionDetail { summary: row.into(), meta, config }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchSolutionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

/// `PATCH /api/v1/solutions/{id}`: rename, edit notes, or update tags on an owned solution.
pub async fn patch(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id): Path<Uuid>,
    ApiJson(req): ApiJson<PatchSolutionRequest>,
) -> ApiResult<Json<SolutionSummary>> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let updated = store::update_metadata(state.db(), id, caller.user_id, req.title, req.notes, req.tags).await?;
    Ok(Json(updated))
}

/// `DELETE /api/v1/solutions/{id}`: delete an owned solution, its `.fpsol`, `.fpckpt`, and cache entry.
pub async fn delete(State(state): State<AppState>, caller: Entitled, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    store::delete_solution(state.db(), &state.config().data_dir, state.cache(), id, caller.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct PlayerQuery {
    #[serde(default)]
    pub player: Option<u8>,
}

fn check_node_and_player(view: &SolutionView, node: u32, player: Option<u8>) -> ApiResult<()> {
    if node >= view.node_count() {
        return Err(ApiError::not_found("node"));
    }
    if let Some(p) = player {
        if p > 1 {
            return Err(ApiError::invalid_config(format!("player must be 0 (OOP) or 1 (IP), got {p}")));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct ResolveLineQuery {
    #[serde(default)]
    pub line: Option<String>,
}

/// `GET /api/v1/solutions/{id}/resolve?line=...`: resolves a canonical action/runout line
/// against this solution's tree, returning the exact node ID or deepest common prefix when
/// two compared trees diverge.
pub async fn resolve_line(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(id_or_slug): Path<String>,
    Query(q): Query<ResolveLineQuery>,
) -> ApiResult<Json<ResolvedLineView>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    let line = q.line.unwrap_or_default();
    let resolved = tokio::task::spawn_blocking(move || view.resolve_line_best(&line))
        .await
        .map_err(|e| ApiError::internal("resolve line task", e))?;
    Ok(Json(resolved))
}

/// `GET /api/v1/solutions/{id}/nodes/{node}`: node metadata, breadcrumb path, combos,
/// strategy, range aggregate action frequencies, and 13×13 aggregated cell matrix.
pub async fn node(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((id_or_slug, node_id)): Path<(String, u32)>,
    Query(q): Query<PlayerQuery>,
) -> ApiResult<Json<NodeSnapshot>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    check_node_and_player(&view, node_id, q.player)?;
    let snapshot = tokio::task::spawn_blocking(move || view.node_snapshot(node_id, q.player))
        .await
        .map_err(|e| ApiError::internal("node snapshot task", e))?
        .map_err(ApiError::invalid_config)?;
    Ok(Json(snapshot))
}

/// `GET /api/v1/solutions/{id}/nodes/{node}/analysis`: per-combo EVs, action EVs, EV regret,
/// showdown equity, EQR, hand-category summary, blocker scores, and `combo_ev_weights`-weighted
/// 13×13 analytics grid.
pub async fn analysis(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((id_or_slug, node_id)): Path<(String, u32)>,
    Query(q): Query<PlayerQuery>,
) -> ApiResult<Json<NodeAnalysisView>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    check_node_and_player(&view, node_id, q.player)?;
    let result = tokio::task::spawn_blocking(move || view.node_analysis(node_id, q.player))
        .await
        .map_err(|e| ApiError::internal("node analysis task", e))?
        .map_err(ApiError::invalid_config)?;
    Ok(Json(result))
}

#[derive(Deserialize)]
pub struct BlockerQuery {
    #[serde(default)]
    pub player: Option<u8>,
    #[serde(default)]
    pub target_node: Option<u32>,
}

/// `GET /api/v1/solutions/{id}/nodes/{node}/blockers`: exact single-card (52-card deck)
/// and per-hero-combo blocker impact on opponent's reaching range and aggregate action
/// frequencies at `node` (when opponent acts here) or an immediate child response node.
pub async fn blockers(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((id_or_slug, node_id)): Path<(String, u32)>,
    Query(q): Query<BlockerQuery>,
) -> ApiResult<Json<BlockerImpactView>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    check_node_and_player(&view, node_id, q.player)?;
    let result = tokio::task::spawn_blocking(move || view.node_blocker_impact(node_id, q.player, q.target_node))
        .await
        .map_err(|e| ApiError::internal("node blocker impact task", e))?
        .map_err(ApiError::invalid_config)?;
    Ok(Json(result))
}

#[derive(Deserialize)]
pub struct RunoutQuery {
    #[serde(default)]
    pub player: Option<u8>,
    #[serde(default)]
    pub combo_index: Option<u32>,
    #[serde(default)]
    pub combo: Option<String>,
}

/// `GET /api/v1/solutions/{id}/nodes/{node}/runouts`: 52-card runout EV & strategy shift matrix
/// for a chance node, either range-wide (`combo_ev_weights`) or for one selected combo.
pub async fn runouts(
    State(state): State<AppState>,
    viewer: Viewer,
    Path((id_or_slug, node_id)): Path<(String, u32)>,
    Query(q): Query<RunoutQuery>,
) -> ApiResult<Json<RunoutMatrix>> {
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    let player = q.player.unwrap_or(0);
    check_node_and_player(&view, node_id, Some(player))?;
    if !matches!(view.tree().node(node_id).kind, NodeKind::Chance { .. }) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_node",
            format!("node {node_id} is not a chance node"),
        ));
    }

    let combo_index = match (q.combo_index, non_empty(q.combo)) {
        (Some(_), Some(_)) => {
            return Err(ApiError::invalid_config("specify either combo_index or combo, not both"));
        }
        (Some(idx), None) => {
            if idx as usize >= NUM_COMBOS {
                return Err(ApiError::invalid_config(format!("combo_index {idx} must be < {NUM_COMBOS}")));
            }
            Some(idx)
        }
        (None, Some(combo_str)) => {
            let parsed = cards::parse_cards(&combo_str).map_err(ApiError::invalid_config)?;
            if parsed.len() != 2 {
                return Err(ApiError::invalid_config("combo must name exactly 2 distinct cards (e.g. AhKh)"));
            }
            Some(range::combo_index(parsed[0], parsed[1]) as u32)
        }
        (None, None) => None,
    };

    let matrix = tokio::task::spawn_blocking(move || view.runout_matrix(node_id, player, combo_index))
        .await
        .map_err(|e| ApiError::internal("runout matrix task", e))?
        .map_err(ApiError::invalid_config)?;
    Ok(Json(matrix))
}

#[derive(Deserialize)]
pub struct ExportQuery {
    #[serde(default)]
    pub format: Option<String>,
}

fn safe_download_stem(row: &store::SolutionRow) -> String {
    if let Some(slug) = &row.slug {
        let clean: String = slug.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if !clean.is_empty() {
            return clean;
        }
    }
    format!("feltprep-{}-{}", row.street, row.id.simple())
}

/// `GET /api/v1/solutions/{id}/export?format=fpsol|json`: download `.fpsol` or CLI-compatible JSON v1/v2/v3.
pub async fn export(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(id_or_slug): Path<String>,
    Query(q): Query<ExportQuery>,
) -> ApiResult<Response> {
    let format = q.format.as_deref().unwrap_or("fpsol").to_ascii_lowercase();
    if format != "fpsol" && format != "json" {
        return Err(ApiError::invalid_config("export format must be `fpsol` or `json`"));
    }
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let stem = safe_download_stem(&row);

    let (bytes, content_type, ext) = if format == "fpsol" {
        let path = state.config().data_dir.join("solutions").join(format!("{}.fpsol", row.id));
        let bytes = tokio::fs::read(&path).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ApiError::not_found("solution")
            } else {
                ApiError::internal("read fpsol export", e)
            }
        })?;
        (bytes, "application/octet-stream", "fpsol")
    } else {
        let view = state.cache().get_or_load(row.id).await?;
        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
            let mut buf = Vec::new();
            view.solution().to_writer(&mut buf)?;
            Ok(buf)
        })
        .await
        .map_err(|e| ApiError::internal("json export task", e))?
        .map_err(|e| ApiError::internal("json export encode", e))?;
        (bytes, "application/json", "json")
    };

    let mut resp = Response::new(Body::from(bytes));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(disp) = HeaderValue::from_str(&format!("attachment; filename=\"{stem}.{ext}\"")) {
        h.insert(header::CONTENT_DISPOSITION, disp);
    }
    Ok(resp)
}

#[derive(Deserialize)]
pub struct ImportQuery {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Option<String>,
}

/// `POST /api/v1/solutions/import`: upload a `.fpsol` binary archive or `postflop` JSON v1/v2/v3 file.
///
/// Enforces size limits, zstd decompression caps, full structure-guard validation, memory
/// fit, and per-user storage quotas before writing atomically to disk and PostgreSQL.
pub async fn import(
    State(state): State<AppState>,
    caller: Entitled,
    Query(q): Query<ImportQuery>,
    ApiBytes(body): ApiBytes,
) -> ApiResult<Response> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    if body.is_empty() {
        return Err(ApiError::bad_request("upload body is empty"));
    }

    let custom_title = match non_empty(q.title) {
        Some(t) => Some(validate_title(&t)?),
        None => None,
    };
    let notes = match q.notes {
        Some(n) => validate_notes(&n)?,
        None => String::new(),
    };
    let tags = match non_empty(q.tags) {
        Some(raw) => {
            let split: Vec<String> = raw.split(',').map(str::to_string).collect();
            normalize_tags(&split)?
        }
        None => Vec::new(),
    };

    let max_uncompressed = (state.config().max_solve_mem_bytes as usize).min(DEFAULT_MAX_UNCOMPRESSED_BYTES);
    let max_view_mem = state.config().max_solve_mem_bytes as usize;

    let _permit = state.preflight_gate().acquire().await.map_err(|e| ApiError::internal("import gate", e))?;
    let decoded = tokio::task::spawn_blocking(move || -> Result<(SolutionView, Vec<u8>), ApiError> {
        let sol = if is_fpsol_magic(&body) {
            Solution::from_fpsol_bytes_with_limit(&body, max_uncompressed).map_err(ApiError::invalid_config)?
        } else {
            Solution::from_reader(body.as_ref()).map_err(ApiError::invalid_config)?
        };
        if sol.config.oop_range.len() > 8192 || sol.config.ip_range.len() > 8192 {
            return Err(ApiError::invalid_config("range strings are limited to 8192 characters"));
        }
        if sol.config.locks.len() > 64 {
            return Err(ApiError::invalid_config("at most 64 node locks per spot"));
        }
        sol.config.validate().map_err(ApiError::invalid_config)?;
        let view = SolutionView::new(sol).map_err(ApiError::invalid_config)?;
        let est = view.estimated_memory_bytes();
        if est > max_view_mem {
            return Err(crate::jobs::memory_error(est as u64, max_view_mem as u64));
        }
        let fpsol = view.solution().to_fpsol_bytes().map_err(|e| ApiError::internal("encode imported fpsol", e))?;
        Ok((view, fpsol))
    })
    .await
    .map_err(|e| ApiError::internal("import decode task", e))??;

    let (view, fpsol) = decoded;
    let file_bytes = fpsol.len() as u64;
    let cfg = state.config();
    let quota_bytes = caller.effective_quota_bytes(cfg.user_storage_bytes);
    store::ensure_quota_room(state.db(), &cfg.data_dir, caller.user_id, file_bytes, quota_bytes).await?;

    let id = Uuid::new_v4();
    let sol = view.solution();
    let board_cards = sol.config.board_cards().map_err(ApiError::invalid_config)?;
    let board = cards::cards_to_string(&board_cards);
    let street = street_name(sol.config.starting_street().map_err(ApiError::invalid_config)?).to_string();
    let title = custom_title.unwrap_or_else(|| default_title(&street, &board, false));

    let sol_dir = cfg.data_dir.join("solutions");
    let fname = format!("{id}.fpsol");
    tokio::task::spawn_blocking(move || write_atomic(&sol_dir, &fname, &fpsol))
        .await
        .map_err(|e| ApiError::internal("import write task", e))?
        .map_err(|e| ApiError::internal("import write", e))?;

    let record = NewSolutionRecord {
        id,
        user_id: caller.user_id,
        title,
        notes,
        tags,
        street,
        board,
        pot: sol.config.starting_pot,
        effective_stack: sol.config.effective_stack,
        payoff_unit: sol.meta.payoff_unit.clone(),
        iterations: sol.meta.iterations,
        exploitability_chips: sol.meta.exploitability_chips,
        exploitability_pct: sol.meta.exploitability_pct_of_pot,
        root_evs: sol.meta.root_evs.zero_sum,
        node_count: sol.node_count,
        has_locks: !sol.config.locks.is_empty(),
        storage_mode: Storage::F32,
        file_bytes,
        checkpoint_bytes: 0,
        parent_solution_id: None,
    };

    let summary = store::register_solution(
        state.db(),
        &cfg.data_dir,
        record,
        quota_bytes,
        cfg.checkpoint_ttl_secs,
        cfg.max_checkpoint_disk_bytes,
    )
    .await
    .map_err(|msg| {
        if msg.contains("storage quota") {
            ApiError::storage_quota_exceeded(0, file_bytes, quota_bytes)
        } else {
            ApiError::internal("register imported solution", msg)
        }
    })?;

    // Warm the cache immediately so opening the imported solution is instant.
    state.cache().put(id, Arc::new(view));

    let mut resp = (StatusCode::CREATED, Json(&summary)).into_response();
    if let Ok(loc) = HeaderValue::from_str(&format!("/api/v1/solutions/{id}")) {
        resp.headers_mut().insert(header::LOCATION, loc);
    }
    Ok(resp)
}

const MAX_EXPLOIT_LOCKS: usize = 64;

/// One pending node lock / strategy override submitted to `/exploit` or `/lock-fit`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockOverrideInput {
    #[serde(default)]
    pub node: Option<u32>,
    #[serde(default)]
    pub line: Option<String>,
    #[serde(default)]
    pub player: Option<u8>,
    #[serde(default)]
    pub freqs: Option<Vec<f64>>,
    #[serde(default)]
    pub strategy: Option<Vec<f64>>,
}

fn resolve_override_inputs(view: &SolutionView, locks: &[LockOverrideInput]) -> Result<Vec<(u32, Vec<f32>)>, String> {
    if locks.len() > MAX_EXPLOIT_LOCKS {
        return Err(format!("at most {MAX_EXPLOIT_LOCKS} node locks may be previewed at once"));
    }
    let tree = view.tree();
    let mut out = Vec::with_capacity(locks.len());
    let mut seen = std::collections::HashSet::with_capacity(locks.len());
    for (idx, item) in locks.iter().enumerate() {
        let tag = format!("locks[{idx}]");
        let node = match (item.node, item.line.as_deref()) {
            (Some(n), None) => {
                if n >= view.node_count() {
                    return Err(format!("{tag}: node {n} is out of range ({} nodes)", view.node_count()));
                }
                n
            }
            (None, Some(line)) => tree.resolve_line(line).map_err(|e| format!("{tag}: {e}"))?,
            (Some(n), Some(line)) => {
                let resolved = tree.resolve_line(line).map_err(|e| format!("{tag}: {e}"))?;
                if resolved != n {
                    return Err(format!("{tag}: node {n} disagrees with line {line:?} (resolves to node {resolved})"));
                }
                n
            }
            (None, None) => return Err(format!("{tag}: must specify either `node` or `line`")),
        };
        if !seen.insert(node) {
            return Err(format!("{tag}: duplicate lock for node {node}"));
        }
        let NodeKind::Decision { player: acting, actions } = &tree.node(node).kind else {
            return Err(format!("{tag}: node {node} is not a decision node"));
        };
        if let Some(p) = item.player {
            if p != *acting {
                return Err(format!("{tag}: node {node} is acted on by player {acting}, not player {p}"));
            }
        }
        let n_combos = view.combo_count(node, *acting)?;
        let nl = NodeLock {
            line: view.node_line(node)?,
            player: *acting,
            freqs: item.freqs.clone(),
            strategy: item.strategy.clone(),
        };
        let expanded = nl.expand(actions.len(), n_combos).map_err(|e| format!("{tag}: {e}"))?;
        out.push((node, expanded));
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploitRequest {
    #[serde(default)]
    pub hero: Option<u8>,
    #[serde(default)]
    pub locks: Vec<LockOverrideInput>,
    #[serde(default)]
    pub inspect_node: Option<u32>,
}

#[derive(Serialize)]
pub struct ExploitResponse {
    #[serde(flatten)]
    pub report: MaxExploitReport,
    pub elapsed_ms: u64,
}

/// `POST /api/v1/solutions/{id}/exploit`: instant Max-Exploit Best Response against
/// pending node lock(s) without re-solving CFR. Requires `Entitled` (D-5, D-14).
pub async fn exploit(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id_or_slug): Path<String>,
    ApiJson(req): ApiJson<ExploitRequest>,
) -> ApiResult<Json<ExploitResponse>> {
    if let Some(h) = req.hero {
        if h > 1 {
            return Err(ApiError::invalid_config(format!("hero must be 0 (OOP) or 1 (IP), got {h}")));
        }
    }
    let viewer = Viewer { user_id: caller.user_id, can_read_unowned: caller.user_id.is_none() };
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;

    let _permit = state.preflight_gate().acquire().await.map_err(|e| ApiError::internal("exploit gate", e))?;
    let started = Instant::now();
    let report = tokio::task::spawn_blocking(move || -> Result<MaxExploitReport, String> {
        let overrides = resolve_override_inputs(&view, &req.locks)?;
        let hero = match req.hero {
            Some(h) => h,
            None => {
                if let Some(nid) = req.inspect_node {
                    if let Some(NodeKind::Decision { player, .. }) =
                        (nid < view.node_count()).then(|| &view.tree().node(nid).kind)
                    {
                        *player
                    } else {
                        0
                    }
                } else if let Some(&(first_node, _)) = overrides.first() {
                    match &view.tree().node(first_node).kind {
                        NodeKind::Decision { player, .. } => 1 - *player,
                        _ => 0,
                    }
                } else {
                    0
                }
            }
        };
        view.max_exploit_report(hero, &overrides, req.inspect_node)
    })
    .await
    .map_err(|e| ApiError::internal("exploit task", e))?
    .map_err(ApiError::invalid_config)?;

    Ok(Json(ExploitResponse { report, elapsed_ms: started.elapsed().as_millis() as u64 }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockFitRequest {
    pub node: u32,
    pub mode: LockSpreadMode,
    pub target_freqs: Vec<f32>,
    #[serde(default)]
    pub combo_indices: Option<Vec<u32>>,
    #[serde(default)]
    pub locks: Vec<LockOverrideInput>,
}

#[derive(Serialize)]
pub struct LockFitResponse {
    #[serde(flatten)]
    pub fit: LockFitResult,
    pub elapsed_ms: u64,
}

/// `POST /api/v1/solutions/{id}/lock-fit`: computes a node-lock strategy hitting
/// `target_freqs` over the selected combos using `direct`, `proportional`,
/// `least_ev_loss`, or `least_exploitable` fitting. Requires `Entitled` (D-5, D-14).
pub async fn lock_fit(
    State(state): State<AppState>,
    caller: Entitled,
    Path(id_or_slug): Path<String>,
    ApiJson(req): ApiJson<LockFitRequest>,
) -> ApiResult<Json<LockFitResponse>> {
    let viewer = Viewer { user_id: caller.user_id, can_read_unowned: caller.user_id.is_none() };
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;

    let _permit = state.preflight_gate().acquire().await.map_err(|e| ApiError::internal("lock-fit gate", e))?;
    let started = Instant::now();
    let fit = tokio::task::spawn_blocking(move || -> Result<LockFitResult, String> {
        let overrides = resolve_override_inputs(&view, &req.locks)?;
        view.fit_lock(req.node, req.mode, &req.target_freqs, req.combo_indices.as_deref(), &overrides)
    })
    .await
    .map_err(|e| ApiError::internal("lock-fit task", e))?
    .map_err(ApiError::invalid_config)?;

    Ok(Json(LockFitResponse { fit, elapsed_ms: started.elapsed().as_millis() as u64 }))
}

const MAX_DRILL_EXCLUDE: usize = 64;

#[derive(Deserialize)]
pub struct DrillQuery {
    #[serde(default)]
    pub hero: Option<u8>,
    #[serde(default)]
    pub street: Option<String>,
    #[serde(default)]
    pub node: Option<u32>,
    #[serde(default)]
    pub close_only: Option<bool>,
    #[serde(default)]
    pub combo: Option<String>,
    #[serde(default)]
    pub exclude: Option<String>,
    #[serde(default)]
    pub seed: Option<u64>,
}

fn parse_drill_exclude(raw: &str) -> Result<Vec<(u32, u32)>, ApiError> {
    let mut out = Vec::new();
    for item in raw.split(',') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.len() >= MAX_DRILL_EXCLUDE {
            return Err(ApiError::invalid_config(format!(
                "exclude list supports at most {MAX_DRILL_EXCLUDE} recent hands"
            )));
        }
        let Some((node_s, combo_s)) = trimmed.split_once(':') else {
            return Err(ApiError::invalid_config(format!(
                "invalid exclude entry {trimmed:?}; expected node:combo_index"
            )));
        };
        let node: u32 = node_s
            .trim()
            .parse()
            .map_err(|_| ApiError::invalid_config(format!("invalid node id in exclude entry {trimmed:?}")))?;
        let combo: u32 = combo_s
            .trim()
            .parse()
            .map_err(|_| ApiError::invalid_config(format!("invalid combo index in exclude entry {trimmed:?}")))?;
        if combo as usize >= NUM_COMBOS {
            return Err(ApiError::invalid_config(format!("exclude combo index {combo} must be < {NUM_COMBOS}")));
        }
        out.push((node, combo));
    }
    Ok(out)
}

fn random_drill_seed() -> u64 {
    let raw = Uuid::new_v4().as_u128();
    let mixed = ((raw >> 64) as u64) ^ (raw as u64);
    if mixed == 0 {
        0x9e37_79b9_7f4a_7c15
    } else {
        mixed
    }
}

/// `GET /api/v1/solutions/{id}/drill`: deals one real reach-weighted practice decision from
/// a featured or user-owned solution with exact action EVs, equilibrium frequencies, and
/// pre-computed EV-loss grade tiers.
pub async fn drill(
    State(state): State<AppState>,
    viewer: Viewer,
    Path(id_or_slug): Path<String>,
    Query(q): Query<DrillQuery>,
) -> ApiResult<Response> {
    if let Some(h) = q.hero {
        if h > 1 {
            return Err(ApiError::invalid_config(format!("hero must be 0 (OOP) or 1 (IP), got {h}")));
        }
    }
    let street = non_empty(q.street).map(|s| s.to_ascii_lowercase());
    if let Some(ref s) = street {
        if !matches!(s.as_str(), "flop" | "turn" | "river") {
            return Err(ApiError::invalid_config("street filter must be flop, turn, or river"));
        }
    }
    let exclude = match non_empty(q.exclude) {
        Some(raw) => parse_drill_exclude(&raw)?,
        None => Vec::new(),
    };
    let row = store::get_accessible(state.db(), &id_or_slug, viewer).await?;
    let view = state.cache().get_or_load(row.id).await?;
    if let Some(node_id) = q.node {
        check_node_and_player(&view, node_id, q.hero)?;
    }

    let filter = DrillFilter {
        hero: q.hero,
        street,
        node: q.node,
        close_only: q.close_only.unwrap_or(false),
        combo: non_empty(q.combo),
        exclude,
    };
    let seed = q.seed.unwrap_or_else(random_drill_seed);

    let spot: DrillSpotView = tokio::task::spawn_blocking(move || view.drill_spot(&filter, seed))
        .await
        .map_err(|e| ApiError::internal("drill spot task", e))?
        .map_err(ApiError::invalid_config)?;

    let mut resp = Json(spot).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}
