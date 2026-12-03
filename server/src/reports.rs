//! Crash-resumable PostgreSQL-backed `AggregateReportRunner`.
//!
//! Solves canonical or custom flop subsets sequentially inside `JobManager`'s single-solve
//! memory & Rayon thread budget so `ubuntu-vm` RAM stays flat (D-8). Each finished flop's
//! compact summary metrics (`report_flops.metrics`) and optional `.fpsol` drill-down archive
//! are persisted immediately upon completion, so:
//!
//! - **Pause** cancels the in-flight flop cleanly, resets it to `pending`, and keeps every
//!   completed flop intact for later **Resume** (even across server restarts).
//! - **Cancel** stops the report cleanly while retaining already-completed flops.
//! - **Graceful shutdown (`SIGTERM`) or hard crash (`SIGKILL`)** never loses completed flops:
//!   on the next non-candidate startup, [`ReportRunner::reconcile_and_resume`] resets any
//!   interrupted `'running'` flop back to `'pending'` and automatically resumes reports that
//!   were `'queued'` or `'running'`.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use engine::cfr::{DcfrParams, Solver};
use engine::config::SolveConfig;
use engine::nlhe::NlheGame;
use engine::query::SolutionView;
use engine::report::{extract_flop_metrics, FlopReportMetrics};
use engine::solution::Solution;
use engine::subsets::{Connectedness, FlopTexture, PairingTexture, SuitTexture, WeightedFlop};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use tokio::sync::{broadcast, Notify};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::jobs::{metric_for, payoff_unit_for, write_atomic, JobManager, Storage};
use crate::store::{self, NewSolutionRecord};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportStatus {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl ReportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ReportStatus::Queued => "queued",
            ReportStatus::Running => "running",
            ReportStatus::Paused => "paused",
            ReportStatus::Completed => "completed",
            ReportStatus::Cancelled => "cancelled",
            ReportStatus::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<ReportStatus> {
        Some(match s {
            "queued" => ReportStatus::Queued,
            "running" => ReportStatus::Running,
            "paused" => ReportStatus::Paused,
            "completed" => ReportStatus::Completed,
            "cancelled" => ReportStatus::Cancelled,
            "failed" => ReportStatus::Failed,
            _ => return None,
        })
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, ReportStatus::Completed | ReportStatus::Cancelled | ReportStatus::Failed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportFlopStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

impl ReportFlopStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ReportFlopStatus::Pending => "pending",
            ReportFlopStatus::Running => "running",
            ReportFlopStatus::Completed => "completed",
            ReportFlopStatus::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<ReportFlopStatus> {
        Some(match s {
            "pending" => ReportFlopStatus::Pending,
            "running" => ReportFlopStatus::Running,
            "completed" => ReportFlopStatus::Completed,
            "failed" => ReportFlopStatus::Failed,
            _ => return None,
        })
    }
}

/// Formats human-readable ETA (`42s`, `4m 12s`, `1h 12m`).
pub fn format_eta(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--".to_string();
    }
    let total = seconds.round() as u64;
    if total < 60 {
        format!("{total}s")
    } else if total < 3600 {
        let m = total / 60;
        let s = total % 60;
        format!("{m}m {s:02}s")
    } else {
        let h = total / 3600;
        let m = (total % 3600) / 60;
        format!("{h}h {m:02}m")
    }
}

/// Formats the canonical SSE progress readout:
/// `flop 18/47 · Ac Kd 7h · 0.27% pot · ETA 4m 12s`.
pub fn format_progress_summary(
    flop_number: usize,
    total_flops: usize,
    board: &str,
    exploitability_pct: Option<f32>,
    eta_seconds: Option<f64>,
) -> String {
    let expl = match exploitability_pct {
        Some(v) if v.is_finite() => format!("{v:.2}% pot"),
        _ => "solving".to_string(),
    };
    let eta = match eta_seconds {
        Some(s) if s.is_finite() && s >= 0.0 => format!("ETA {}", format_eta(s)),
        _ => "ETA --".to_string(),
    };
    format!("flop {flop_number}/{total_flops} · {board} · {expl} · {eta}")
}

/// Live snapshot included in SSE connect and status queries.
#[derive(Clone, Debug, Serialize)]
pub struct ReportLiveProgress {
    pub flop_index: Option<usize>,
    pub board: Option<String>,
    pub iteration: Option<u64>,
    pub exploitability_pct_of_pot: Option<f32>,
    pub completed_flops: usize,
    pub failed_flops: usize,
    pub total_flops: usize,
    pub eta_seconds: Option<f64>,
    pub summary: String,
}

/// Server-sent report events. Each SSE frame's `event:` name matches `type`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReportEvent {
    Snapshot {
        status: ReportStatus,
        completed_flops: usize,
        failed_flops: usize,
        total_flops: usize,
        elapsed_ms: i64,
        live: Option<ReportLiveProgress>,
    },
    Started {
        started_at: DateTime<Utc>,
    },
    FlopStarted {
        flop_index: usize,
        board: String,
        completed_flops: usize,
        total_flops: usize,
        eta_seconds: Option<f64>,
        summary: String,
    },
    FlopProgress {
        flop_index: usize,
        board: String,
        iteration: u64,
        exploitability_pct_of_pot: f32,
        completed_flops: usize,
        total_flops: usize,
        eta_seconds: Option<f64>,
        summary: String,
    },
    FlopCompleted {
        flop_index: usize,
        board: String,
        completed_flops: usize,
        total_flops: usize,
        iterations: u64,
        exploitability_pct_of_pot: f32,
        wall_seconds: f64,
        solution_id: Option<Uuid>,
        eta_seconds: Option<f64>,
        summary: String,
    },
    FlopFailed {
        flop_index: usize,
        board: String,
        error: String,
        completed_flops: usize,
        failed_flops: usize,
        total_flops: usize,
    },
    Paused {
        paused_at: DateTime<Utc>,
        completed_flops: usize,
        total_flops: usize,
    },
    Resumed {
        resumed_at: DateTime<Utc>,
        completed_flops: usize,
        total_flops: usize,
    },
    Completed {
        finished_at: DateTime<Utc>,
        completed_flops: usize,
        failed_flops: usize,
        total_flops: usize,
        elapsed_ms: i64,
    },
    Cancelled {
        finished_at: DateTime<Utc>,
        completed_flops: usize,
        total_flops: usize,
    },
    Failed {
        error: String,
        finished_at: DateTime<Utc>,
    },
}

impl ReportEvent {
    pub fn name(&self) -> &'static str {
        match self {
            ReportEvent::Snapshot { .. } => "snapshot",
            ReportEvent::Started { .. } => "started",
            ReportEvent::FlopStarted { .. } => "flop_started",
            ReportEvent::FlopProgress { .. } => "flop_progress",
            ReportEvent::FlopCompleted { .. } => "flop_completed",
            ReportEvent::FlopFailed { .. } => "flop_failed",
            ReportEvent::Paused { .. } => "paused",
            ReportEvent::Resumed { .. } => "resumed",
            ReportEvent::Completed { .. } => "completed",
            ReportEvent::Cancelled { .. } => "cancelled",
            ReportEvent::Failed { .. } => "failed",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, ReportEvent::Completed { .. } | ReportEvent::Cancelled { .. } | ReportEvent::Failed { .. })
    }
}

/// Summary DTO for a report (list & create responses).
#[derive(Clone, Debug, Serialize)]
pub struct ReportSummary {
    pub id: Uuid,
    pub title: String,
    pub notes: String,
    pub status: ReportStatus,
    pub subset_id: String,
    pub storage: Storage,
    pub payoff_unit: String,
    pub metric: &'static str,
    pub save_solutions: bool,
    pub lines: Vec<String>,
    pub total_flops: usize,
    pub completed_flops: usize,
    pub failed_flops: usize,
    pub estimated_flop_bytes: u64,
    pub estimated_total_seconds: f64,
    pub elapsed_ms: i64,
    pub eta_seconds: Option<f64>,
    pub live: Option<ReportLiveProgress>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub paused_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
    pub events_url: String,
}

/// Lightweight per-flop status row returned by `GET /api/v1/reports/{id}`.
#[derive(Clone, Debug, Serialize)]
pub struct ReportFlopSummary {
    pub flop_index: usize,
    pub board: String,
    pub weight: f64,
    pub high_card: String,
    pub suit_texture: String,
    pub pairing: String,
    pub connectedness: String,
    pub status: ReportFlopStatus,
    pub iterations: u64,
    pub exploitability_chips: Option<f32>,
    pub exploitability_pct_of_pot: Option<f32>,
    pub wall_seconds: Option<f64>,
    pub solution_id: Option<Uuid>,
    pub error: Option<String>,
}

/// Everything needed to create and enqueue a new aggregate flop report.
pub struct NewReport {
    pub owner: Option<Uuid>,
    pub title: String,
    pub notes: String,
    pub subset_id: String,
    pub storage: Storage,
    pub save_solutions: bool,
    pub config: SolveConfig,
    pub lines: Vec<String>,
    pub flops: Vec<WeightedFlop>,
    pub estimated_flop_bytes: u64,
    pub estimated_total_secs: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopReason {
    None,
    Pause,
    Cancel,
    Shutdown,
}

struct ActiveReportHandle {
    cancel: Arc<AtomicBool>,
    stop_reason: Mutex<StopReason>,
    live: Mutex<Option<ReportLiveProgress>>,
    tx: broadcast::Sender<ReportEvent>,
}

impl ActiveReportHandle {
    fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            stop_reason: Mutex::new(StopReason::None),
            live: Mutex::new(None),
            tx,
        }
    }

    fn reset_for_resume(&self) {
        self.cancel.store(false, Ordering::SeqCst);
        *lock(&self.stop_reason) = StopReason::None;
    }

    fn request_stop(&self, reason: StopReason) {
        let mut r = lock(&self.stop_reason);
        // Cancel overrides Pause; Shutdown overrides None.
        match (*r, reason) {
            (_, StopReason::Cancel) => *r = StopReason::Cancel,
            (StopReason::None, other) => *r = other,
            (StopReason::Pause, StopReason::Shutdown) => *r = StopReason::Shutdown,
            _ => {}
        }
        self.cancel.store(true, Ordering::SeqCst);
    }

    fn reason(&self) -> StopReason {
        *lock(&self.stop_reason)
    }

    fn set_live(&self, p: Option<ReportLiveProgress>) {
        *lock(&self.live) = p;
    }

    fn get_live(&self) -> Option<ReportLiveProgress> {
        lock(&self.live).clone()
    }

    fn emit(&self, ev: ReportEvent) {
        let _ = self.tx.send(ev);
    }
}

#[derive(Default)]
struct RunnerState {
    handles: HashMap<Uuid, Arc<ActiveReportHandle>>,
    queue: VecDeque<Uuid>,
    running: Option<Uuid>,
}

struct Inner {
    db: PgPool,
    jobs: JobManager,
    accepting: AtomicBool,
    shutting_down: AtomicBool,
    state: Mutex<RunnerState>,
    wake: Notify,
    idle: Notify,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Crash-resumable background runner for multi-flop aggregate reports.
#[derive(Clone)]
pub struct ReportRunner(Arc<Inner>);

#[derive(sqlx::FromRow)]
pub struct ReportRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub title: String,
    pub notes: String,
    pub status: String,
    pub subset_id: String,
    pub storage_mode: String,
    pub payoff_unit: String,
    pub save_solutions: bool,
    pub config: Value,
    pub lines: Vec<String>,
    pub total_flops: i32,
    pub completed_flops: i32,
    pub failed_flops: i32,
    pub estimated_flop_bytes: i64,
    pub estimated_total_secs: f64,
    pub elapsed_ms: i64,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub paused_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
pub struct ReportFlopRow {
    pub flop_index: i32,
    pub board: String,
    pub weight: f64,
    pub high_card: String,
    pub suit_texture: String,
    pub pairing: String,
    pub connectedness: String,
    pub status: String,
    pub iterations: i64,
    pub exploitability_chips: Option<f32>,
    pub exploitability_pct: Option<f32>,
    pub wall_seconds: Option<f64>,
    pub solution_id: Option<Uuid>,
    pub metrics: Option<Value>,
    pub error: Option<String>,
}

macro_rules! select_reports {
    ($tail:literal) => {
        concat!(
            "SELECT id, user_id, title, notes, status, subset_id, storage_mode, payoff_unit, save_solutions, \
             config, lines, total_flops, completed_flops, failed_flops, estimated_flop_bytes, estimated_total_secs, \
             elapsed_ms, error, created_at, started_at, paused_at, finished_at, updated_at FROM reports ",
            $tail
        )
    };
}

macro_rules! select_report_flops {
    ($tail:literal) => {
        concat!(
            "SELECT flop_index, board, weight, high_card, suit_texture, pairing, connectedness, status, iterations, \
             exploitability_chips, exploitability_pct, wall_seconds, solution_id, metrics, error FROM report_flops ",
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

pub fn estimate_eta_seconds(
    completed_flops: usize,
    failed_flops: usize,
    total_flops: usize,
    elapsed_ms: i64,
    estimated_total_secs: f64,
) -> Option<f64> {
    let done = completed_flops + failed_flops;
    let remaining = total_flops.saturating_sub(done);
    if remaining == 0 {
        return Some(0.0);
    }
    if completed_flops > 0 && elapsed_ms > 0 {
        let avg_secs = (elapsed_ms as f64 / 1000.0) / completed_flops as f64;
        Some(avg_secs * remaining as f64)
    } else if estimated_total_secs > 0.0 && total_flops > 0 {
        Some((estimated_total_secs / total_flops as f64) * remaining as f64)
    } else {
        None
    }
}

impl ReportRow {
    pub fn to_summary(&self, live: Option<ReportLiveProgress>) -> ReportSummary {
        let status = ReportStatus::parse(&self.status).unwrap_or(ReportStatus::Failed);
        let completed = self.completed_flops.max(0) as usize;
        let failed = self.failed_flops.max(0) as usize;
        let total = self.total_flops.max(1) as usize;
        let eta = if status.is_terminal() {
            Some(0.0)
        } else {
            live.as_ref()
                .and_then(|l| l.eta_seconds)
                .or_else(|| estimate_eta_seconds(completed, failed, total, self.elapsed_ms, self.estimated_total_secs))
        };
        ReportSummary {
            id: self.id,
            title: self.title.clone(),
            notes: self.notes.clone(),
            status,
            subset_id: self.subset_id.clone(),
            storage: storage_of(&self.storage_mode),
            payoff_unit: self.payoff_unit.clone(),
            metric: if self.payoff_unit == "cste" { "nashconv" } else { "exploitability" },
            save_solutions: self.save_solutions,
            lines: self.lines.clone(),
            total_flops: total,
            completed_flops: completed,
            failed_flops: failed,
            estimated_flop_bytes: self.estimated_flop_bytes.max(0) as u64,
            estimated_total_seconds: self.estimated_total_secs,
            elapsed_ms: self.elapsed_ms,
            eta_seconds: eta,
            live,
            error: self.error.clone(),
            created_at: self.created_at,
            started_at: self.started_at,
            paused_at: self.paused_at,
            finished_at: self.finished_at,
            updated_at: self.updated_at,
            events_url: format!("/api/v1/reports/{}/events", self.id),
        }
    }
}

impl ReportFlopRow {
    pub fn to_summary(&self) -> ReportFlopSummary {
        ReportFlopSummary {
            flop_index: self.flop_index.max(0) as usize,
            board: self.board.clone(),
            weight: self.weight,
            high_card: self.high_card.clone(),
            suit_texture: self.suit_texture.clone(),
            pairing: self.pairing.clone(),
            connectedness: self.connectedness.clone(),
            status: ReportFlopStatus::parse(&self.status).unwrap_or(ReportFlopStatus::Pending),
            iterations: self.iterations.max(0) as u64,
            exploitability_chips: self.exploitability_chips,
            exploitability_pct_of_pot: self.exploitability_pct,
            wall_seconds: self.wall_seconds,
            solution_id: self.solution_id,
            error: self.error.clone(),
        }
    }

    pub fn texture(&self) -> FlopTexture {
        let high_rank =
            engine::cards::RANK_CHARS.iter().position(|&c| self.high_card.starts_with(c)).unwrap_or(12) as u8;
        let suit_texture = match self.suit_texture.as_str() {
            "monotone" => SuitTexture::Monotone,
            "two_tone" => SuitTexture::TwoTone,
            _ => SuitTexture::Rainbow,
        };
        let pairing = match self.pairing.as_str() {
            "paired" => PairingTexture::Paired,
            "trips" => PairingTexture::Trips,
            _ => PairingTexture::Unpaired,
        };
        let connectedness = match self.connectedness.as_str() {
            "connected" => Connectedness::Connected,
            _ => Connectedness::Disconnected,
        };
        FlopTexture {
            high_card_rank: high_rank,
            high_card: self.high_card.clone(),
            high_card_group: format!("{}-high", self.high_card),
            suit_texture,
            pairing,
            connectedness,
        }
    }
}

impl ReportRunner {
    /// Creates a new `ReportRunner` sharing `jobs`'s dedicated Rayon pool and memory budget.
    /// When `accepting` is true (non-candidate mode), spawns the sequential background loop.
    pub fn new(db: PgPool, jobs: JobManager, accepting: bool) -> Self {
        let runner = ReportRunner(Arc::new(Inner {
            db,
            jobs,
            accepting: AtomicBool::new(accepting),
            shutting_down: AtomicBool::new(false),
            state: Mutex::new(RunnerState::default()),
            wake: Notify::new(),
            idle: Notify::new(),
        }));
        if accepting {
            let bg = runner.clone();
            tokio::spawn(async move { bg.worker_loop().await });
        }
        runner
    }

    pub fn is_accepting(&self) -> bool {
        self.0.accepting.load(Ordering::SeqCst)
    }

    /// Reconciles interrupted in-flight flops from a previous crash/restart and re-enqueues
    /// any `'queued'` or `'running'` reports automatically. Never called in candidate mode.
    pub async fn reconcile_and_resume(&self) -> Result<(u64, usize), sqlx::Error> {
        let reset =
            sqlx::query("UPDATE report_flops SET status = 'pending', started_at = NULL WHERE status = 'running'")
                .execute(&self.0.db)
                .await?
                .rows_affected();

        let ids: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM reports WHERE status IN ('queued', 'running') ORDER BY created_at ASC")
                .fetch_all(&self.0.db)
                .await?;

        let count = ids.len();
        for id in ids {
            self.enqueue_existing(id);
        }
        Ok((reset, count))
    }

    fn ensure_handle(&self, id: Uuid) -> Arc<ActiveReportHandle> {
        let mut s = lock(&self.0.state);
        s.handles.entry(id).or_insert_with(|| Arc::new(ActiveReportHandle::new())).clone()
    }

    fn enqueue_existing(&self, id: Uuid) {
        let handle = self.ensure_handle(id);
        handle.reset_for_resume();
        {
            let mut s = lock(&self.0.state);
            if s.running != Some(id) && !s.queue.contains(&id) {
                s.queue.push_back(id);
            }
        }
        self.0.wake.notify_one();
    }

    pub fn live_progress(&self, id: Uuid) -> Option<ReportLiveProgress> {
        let s = lock(&self.0.state);
        s.handles.get(&id).and_then(|h| h.get_live())
    }

    /// Subscribes to live SSE events for `id`, returning a receiver for all future events.
    pub fn subscribe(&self, id: Uuid) -> broadcast::Receiver<ReportEvent> {
        let handle = self.ensure_handle(id);
        handle.tx.subscribe()
    }

    /// Creates a new aggregate flop report in PostgreSQL and enqueues it for sequential execution.
    pub async fn create(&self, new: NewReport) -> ApiResult<ReportSummary> {
        if !self.is_accepting() {
            return Err(ApiError::unavailable("not_accepting", "this server is not accepting reports right now"));
        }
        let budget = self.0.jobs.limits().max_solve_mem_bytes;
        if new.estimated_flop_bytes > budget {
            return Err(crate::jobs::memory_error(new.estimated_flop_bytes, budget));
        }

        let id = Uuid::new_v4();
        let now = Utc::now();
        let config_json = serde_json::to_value(&new.config).map_err(|e| ApiError::internal("serialize config", e))?;
        let payoff_unit = payoff_unit_for(&new.config);
        let total_flops = new.flops.len() as i32;

        let mut tx = self.0.db.begin().await.map_err(ApiError::db)?;
        sqlx::query(
            "INSERT INTO reports (id, user_id, title, notes, status, subset_id, storage_mode, payoff_unit, \
             save_solutions, config, lines, total_flops, estimated_flop_bytes, estimated_total_secs, \
             created_at, updated_at) \
             VALUES ($1, $2, $3, $4, 'queued', $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)",
        )
        .bind(id)
        .bind(new.owner)
        .bind(&new.title)
        .bind(&new.notes)
        .bind(&new.subset_id)
        .bind(new.storage.as_str())
        .bind(payoff_unit)
        .bind(new.save_solutions)
        .bind(&config_json)
        .bind(&new.lines)
        .bind(total_flops)
        .bind(new.estimated_flop_bytes as i64)
        .bind(new.estimated_total_secs)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::db)?;

        for (idx, wf) in new.flops.iter().enumerate() {
            sqlx::query(
                "INSERT INTO report_flops (report_id, flop_index, board, weight, high_card, suit_texture, \
                 pairing, connectedness, status) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'pending')",
            )
            .bind(id)
            .bind(idx as i32)
            .bind(&wf.board)
            .bind(wf.weight)
            .bind(&wf.texture.high_card)
            .bind(wf.texture.suit_texture.as_str())
            .bind(wf.texture.pairing.as_str())
            .bind(wf.texture.connectedness.as_str())
            .execute(&mut *tx)
            .await
            .map_err(ApiError::db)?;
        }

        tx.commit().await.map_err(ApiError::db)?;

        self.enqueue_existing(id);

        let row = self.get_row(id, new.owner).await?;
        Ok(row.to_summary(self.live_progress(id)))
    }

    pub async fn get_row(&self, id: Uuid, owner: Option<Uuid>) -> ApiResult<ReportRow> {
        let row: Option<ReportRow> = match owner {
            Some(uid) => sqlx::query_as(select_reports!("WHERE id = $1 AND user_id = $2"))
                .bind(id)
                .bind(uid)
                .fetch_optional(&self.0.db)
                .await
                .map_err(ApiError::db)?,
            None => sqlx::query_as(select_reports!("WHERE id = $1 AND user_id IS NULL"))
                .bind(id)
                .fetch_optional(&self.0.db)
                .await
                .map_err(ApiError::db)?,
        };
        row.ok_or_else(|| ApiError::not_found("report"))
    }

    pub async fn list_rows(
        &self,
        owner: Option<Uuid>,
        status: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> ApiResult<(Vec<ReportRow>, i64)> {
        let (rows, total): (Vec<ReportRow>, i64) = match (owner, status) {
            (Some(uid), Some(st)) => {
                let r = sqlx::query_as(select_reports!(
                    "WHERE user_id = $1 AND status = $2 ORDER BY created_at DESC LIMIT $3 OFFSET $4"
                ))
                .bind(uid)
                .bind(st)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.0.db)
                .await
                .map_err(ApiError::db)?;
                let c: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE user_id = $1 AND status = $2")
                    .bind(uid)
                    .bind(st)
                    .fetch_one(&self.0.db)
                    .await
                    .map_err(ApiError::db)?;
                (r, c)
            }
            (Some(uid), None) => {
                let r =
                    sqlx::query_as(select_reports!("WHERE user_id = $1 ORDER BY created_at DESC LIMIT $2 OFFSET $3"))
                        .bind(uid)
                        .bind(limit)
                        .bind(offset)
                        .fetch_all(&self.0.db)
                        .await
                        .map_err(ApiError::db)?;
                let c: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE user_id = $1")
                    .bind(uid)
                    .fetch_one(&self.0.db)
                    .await
                    .map_err(ApiError::db)?;
                (r, c)
            }
            (None, Some(st)) => {
                let r = sqlx::query_as(select_reports!(
                    "WHERE user_id IS NULL AND status = $1 ORDER BY created_at DESC LIMIT $2 OFFSET $3"
                ))
                .bind(st)
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.0.db)
                .await
                .map_err(ApiError::db)?;
                let c: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE user_id IS NULL AND status = $1")
                    .bind(st)
                    .fetch_one(&self.0.db)
                    .await
                    .map_err(ApiError::db)?;
                (r, c)
            }
            (None, None) => {
                let r = sqlx::query_as(select_reports!(
                    "WHERE user_id IS NULL ORDER BY created_at DESC LIMIT $1 OFFSET $2"
                ))
                .bind(limit)
                .bind(offset)
                .fetch_all(&self.0.db)
                .await
                .map_err(ApiError::db)?;
                let c: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE user_id IS NULL")
                    .fetch_one(&self.0.db)
                    .await
                    .map_err(ApiError::db)?;
                (r, c)
            }
        };
        Ok((rows, total))
    }

    pub async fn list_flops(&self, report_id: Uuid) -> ApiResult<Vec<ReportFlopRow>> {
        sqlx::query_as(select_report_flops!("WHERE report_id = $1 ORDER BY flop_index ASC"))
            .bind(report_id)
            .fetch_all(&self.0.db)
            .await
            .map_err(ApiError::db)
    }

    /// Pauses a `queued` or `running` report cleanly. Completed flops stay persisted.
    pub async fn pause(&self, id: Uuid, owner: Option<Uuid>) -> ApiResult<ReportSummary> {
        let row = self.get_row(id, owner).await?;
        let status = ReportStatus::parse(&row.status).unwrap_or(ReportStatus::Failed);
        if status == ReportStatus::Paused {
            return Ok(row.to_summary(self.live_progress(id)));
        }
        if !matches!(status, ReportStatus::Queued | ReportStatus::Running) {
            return Err(ApiError::invalid_config(format!("cannot pause a report in `{}` state", row.status)));
        }

        let was_queued = {
            let mut s = lock(&self.0.state);
            let before = s.queue.len();
            s.queue.retain(|&q| q != id);
            let removed = s.queue.len() != before;
            if let Some(h) = s.handles.get(&id) {
                h.request_stop(StopReason::Pause);
            }
            removed && s.running != Some(id)
        };

        if was_queued {
            let now = Utc::now();
            sqlx::query("UPDATE reports SET status = 'paused', paused_at = $2, updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?;
            if let Some(h) = lock(&self.0.state).handles.get(&id).cloned() {
                h.set_live(None);
                h.emit(ReportEvent::Paused {
                    paused_at: now,
                    completed_flops: row.completed_flops.max(0) as usize,
                    total_flops: row.total_flops.max(1) as usize,
                });
            }
        }
        let updated = self.get_row(id, owner).await?;
        Ok(updated.to_summary(self.live_progress(id)))
    }

    /// Resumes a `paused` (or `failed` with pending flops) report, even after a server restart.
    pub async fn resume(&self, id: Uuid, owner: Option<Uuid>) -> ApiResult<ReportSummary> {
        if !self.is_accepting() {
            return Err(ApiError::unavailable("not_accepting", "this server is not accepting reports right now"));
        }
        let row = self.get_row(id, owner).await?;
        let status = ReportStatus::parse(&row.status).unwrap_or(ReportStatus::Failed);
        if matches!(status, ReportStatus::Queued | ReportStatus::Running) {
            return Ok(row.to_summary(self.live_progress(id)));
        }
        if !matches!(status, ReportStatus::Paused | ReportStatus::Failed) {
            return Err(ApiError::invalid_config(format!("cannot resume a report in `{}` state", row.status)));
        }

        // Reset any failed/running flops back to pending when resuming a failed report,
        // while keeping every completed flop intact!
        sqlx::query(
            "UPDATE report_flops SET status = 'pending', error = NULL, started_at = NULL \
             WHERE report_id = $1 AND status IN ('running', 'failed')",
        )
        .bind(id)
        .execute(&self.0.db)
        .await
        .map_err(ApiError::db)?;

        let now = Utc::now();
        sqlx::query(
            "UPDATE reports SET status = 'queued', paused_at = NULL, finished_at = NULL, error = NULL, \
             failed_flops = 0, updated_at = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(now)
        .execute(&self.0.db)
        .await
        .map_err(ApiError::db)?;

        self.enqueue_existing(id);
        let handle = self.ensure_handle(id);
        handle.emit(ReportEvent::Resumed {
            resumed_at: now,
            completed_flops: row.completed_flops.max(0) as usize,
            total_flops: row.total_flops.max(1) as usize,
        });

        let updated = self.get_row(id, owner).await?;
        Ok(updated.to_summary(self.live_progress(id)))
    }

    /// Cancels a `queued`, `running`, or `paused` report cleanly.
    pub async fn cancel(&self, id: Uuid, owner: Option<Uuid>) -> ApiResult<ReportSummary> {
        let row = self.get_row(id, owner).await?;
        let status = ReportStatus::parse(&row.status).unwrap_or(ReportStatus::Failed);
        if status.is_terminal() {
            return Ok(row.to_summary(self.live_progress(id)));
        }

        let is_running = {
            let mut s = lock(&self.0.state);
            s.queue.retain(|&q| q != id);
            if let Some(h) = s.handles.get(&id) {
                h.request_stop(StopReason::Cancel);
            }
            s.running == Some(id)
        };

        if !is_running {
            let now = Utc::now();
            sqlx::query(
                "UPDATE report_flops SET status = 'pending', started_at = NULL \
                 WHERE report_id = $1 AND status = 'running'",
            )
            .bind(id)
            .execute(&self.0.db)
            .await
            .map_err(ApiError::db)?;
            sqlx::query("UPDATE reports SET status = 'cancelled', finished_at = $2, updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(now)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?;
            if let Some(h) = lock(&self.0.state).handles.get(&id).cloned() {
                h.set_live(None);
                h.emit(ReportEvent::Cancelled {
                    finished_at: now,
                    completed_flops: row.completed_flops.max(0) as usize,
                    total_flops: row.total_flops.max(1) as usize,
                });
            }
        }
        let updated = self.get_row(id, owner).await?;
        Ok(updated.to_summary(self.live_progress(id)))
    }

    pub async fn update_metadata(
        &self,
        id: Uuid,
        owner: Option<Uuid>,
        title: Option<String>,
        notes: Option<String>,
    ) -> ApiResult<ReportSummary> {
        let row = self.get_row(id, owner).await?;
        let new_title = match title {
            Some(t) => store::validate_title(&t)?,
            None => row.title,
        };
        let new_notes = match notes {
            Some(n) => store::validate_notes(&n)?,
            None => row.notes,
        };
        sqlx::query("UPDATE reports SET title = $2, notes = $3, updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(&new_title)
            .bind(&new_notes)
            .execute(&self.0.db)
            .await
            .map_err(ApiError::db)?;
        let updated = self.get_row(id, owner).await?;
        Ok(updated.to_summary(self.live_progress(id)))
    }

    /// Cancels if active and deletes the report row (cascading to `report_flops`).
    pub async fn delete(&self, id: Uuid, owner: Option<Uuid>) -> ApiResult<()> {
        let row = self.get_row(id, owner).await?;
        let status = ReportStatus::parse(&row.status).unwrap_or(ReportStatus::Failed);
        if !status.is_terminal() {
            let _ = self.cancel(id, owner).await;
            // Wait briefly if it was actively running so the worker finishes its cancellation before DELETE.
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let still_running = lock(&self.0.state).running == Some(id);
                if !still_running || Instant::now() >= deadline {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
        let r = match owner {
            Some(uid) => sqlx::query("DELETE FROM reports WHERE id = $1 AND user_id = $2")
                .bind(id)
                .bind(uid)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?,
            None => sqlx::query("DELETE FROM reports WHERE id = $1 AND user_id IS NULL")
                .bind(id)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?,
        };
        if r.rows_affected() == 0 {
            return Err(ApiError::not_found("report"));
        }
        lock(&self.0.state).handles.remove(&id);
        Ok(())
    }

    /// Stops accepting new reports and interrupts any in-flight flop cleanly WITHOUT marking
    /// the report cancelled — leaving `'running'` reports intact in PostgreSQL so they
    /// auto-resume on the next boot without losing any completed flops.
    pub async fn shutdown(&self, timeout: Duration) {
        self.0.accepting.store(false, Ordering::SeqCst);
        self.0.shutting_down.store(true, Ordering::SeqCst);
        {
            let mut s = lock(&self.0.state);
            s.queue.clear();
            if let Some(id) = s.running {
                if let Some(h) = s.handles.get(&id) {
                    h.request_stop(StopReason::Shutdown);
                }
            }
        }
        self.0.wake.notify_waiters();

        let deadline = Instant::now() + timeout;
        loop {
            let notified = self.0.idle.notified();
            if lock(&self.0.state).running.is_none() {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                tracing::warn!("report runner shutdown timeout with flop still running");
                break;
            }
            let _ = tokio::time::timeout(left, notified).await;
        }
    }

    async fn worker_loop(&self) {
        loop {
            if self.0.shutting_down.load(Ordering::SeqCst) {
                return;
            }
            let next = {
                let mut s = lock(&self.0.state);
                if let Some(id) = s.queue.pop_front() {
                    s.running = Some(id);
                    Some(id)
                } else {
                    None
                }
            };
            match next {
                Some(id) => {
                    self.run_report(id).await;
                    {
                        let mut s = lock(&self.0.state);
                        s.running = None;
                    }
                    self.0.idle.notify_waiters();
                }
                None => {
                    let notified = self.0.wake.notified();
                    if self.0.shutting_down.load(Ordering::SeqCst) {
                        return;
                    }
                    let _ = tokio::time::timeout(Duration::from_secs(5), notified).await;
                }
            }
        }
    }

    async fn effective_quota_for(&self, owner: Option<Uuid>) -> u64 {
        let default_quota = self.0.jobs.limits().user_storage_bytes;
        let Some(uid) = owner else {
            return u64::MAX; // selfhost mode
        };
        let role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
            .bind(uid)
            .fetch_optional(&self.0.db)
            .await
            .ok()
            .flatten();
        if role.as_deref() == Some("owner") {
            u64::MAX
        } else {
            default_quota
        }
    }

    async fn run_report(&self, report_id: Uuid) {
        let handle = self.ensure_handle(report_id);
        let row: Option<ReportRow> = match sqlx::query_as(select_reports!("WHERE id = $1"))
            .bind(report_id)
            .fetch_optional(&self.0.db)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(report = %report_id, kind = crate::error::db_error_kind(&e), "could not load report");
                return;
            }
        };
        let Some(row) = row else {
            return;
        };

        let base_cfg: SolveConfig = match serde_json::from_value(row.config.clone()) {
            Ok(c) => c,
            Err(e) => {
                self.mark_failed(report_id, &handle, format!("corrupt report config: {e}")).await;
                return;
            }
        };

        let storage = storage_of(&row.storage_mode);
        let total_flops = row.total_flops.max(1) as usize;
        let mut completed_flops = row.completed_flops.max(0) as usize;
        let mut failed_flops = row.failed_flops.max(0) as usize;
        let mut elapsed_ms = row.elapsed_ms.max(0);
        let est_flop_bytes = row.estimated_flop_bytes.max(0) as u64;
        let est_total_secs = row.estimated_total_secs;
        let user_quota_bytes = self.effective_quota_for(row.user_id).await;

        let started_at = row.started_at.unwrap_or_else(Utc::now);
        if let Err(e) = sqlx::query(
            "UPDATE reports SET status = 'running', started_at = COALESCE(started_at, $2), \
             paused_at = NULL, updated_at = now() WHERE id = $1",
        )
        .bind(report_id)
        .bind(started_at)
        .execute(&self.0.db)
        .await
        {
            tracing::warn!(report = %report_id, kind = crate::error::db_error_kind(&e), "could not mark report running");
        }
        handle.emit(ReportEvent::Started { started_at });

        loop {
            if self.check_stop(report_id, &handle, completed_flops, total_flops).await {
                return;
            }

            // Pick the next pending flop in canonical order.
            let next_flop: Option<ReportFlopRow> = match sqlx::query_as(select_report_flops!(
                "WHERE report_id = $1 AND status = 'pending' ORDER BY flop_index ASC LIMIT 1"
            ))
            .bind(report_id)
            .fetch_optional(&self.0.db)
            .await
            {
                Ok(f) => f,
                Err(e) => {
                    self.mark_failed(
                        report_id,
                        &handle,
                        format!("database error fetching next flop ({})", crate::error::db_error_kind(&e)),
                    )
                    .await;
                    return;
                }
            };

            let Some(flop) = next_flop else {
                // Every flop is completed or failed!
                let now = Utc::now();
                let final_status = if completed_flops == 0 && failed_flops > 0 {
                    ReportStatus::Failed
                } else {
                    ReportStatus::Completed
                };
                let err_msg = if final_status == ReportStatus::Failed {
                    Some("all flops in this report failed".to_string())
                } else {
                    None
                };
                let _ = sqlx::query(
                    "UPDATE reports SET status = $2, completed_flops = $3, failed_flops = $4, elapsed_ms = $5, \
                     error = $6, finished_at = $7, updated_at = $7 WHERE id = $1",
                )
                .bind(report_id)
                .bind(final_status.as_str())
                .bind(completed_flops as i32)
                .bind(failed_flops as i32)
                .bind(elapsed_ms)
                .bind(&err_msg)
                .bind(now)
                .execute(&self.0.db)
                .await;
                handle.set_live(None);
                if final_status == ReportStatus::Failed {
                    handle.emit(ReportEvent::Failed { error: err_msg.unwrap_or_default(), finished_at: now });
                } else {
                    handle.emit(ReportEvent::Completed {
                        finished_at: now,
                        completed_flops,
                        failed_flops,
                        total_flops,
                        elapsed_ms,
                    });
                }
                return;
            };

            // Acquire shared compute slot so RAM & CPU stay strictly bounded with JobManager.
            let Some(_slot) = self.0.jobs.acquire_compute_slot(est_flop_bytes, &handle.cancel).await else {
                if self.check_stop(report_id, &handle, completed_flops, total_flops).await {
                    return;
                }
                // Server stopped accepting without explicit stop reason (graceful shutdown).
                handle.set_live(None);
                return;
            };

            let flop_index = flop.flop_index.max(0) as usize;
            let flop_num = completed_flops + failed_flops + 1;
            let board = flop.board.clone();
            let eta_start =
                estimate_eta_seconds(completed_flops, failed_flops, total_flops, elapsed_ms, est_total_secs);
            let start_summary = format_progress_summary(flop_num, total_flops, &board, None, eta_start);

            let _ = sqlx::query(
                "UPDATE report_flops SET status = 'running', started_at = now() \
                 WHERE report_id = $1 AND flop_index = $2",
            )
            .bind(report_id)
            .bind(flop.flop_index)
            .execute(&self.0.db)
            .await;

            handle.set_live(Some(ReportLiveProgress {
                flop_index: Some(flop_index),
                board: Some(board.clone()),
                iteration: Some(0),
                exploitability_pct_of_pot: None,
                completed_flops,
                failed_flops,
                total_flops,
                eta_seconds: eta_start,
                summary: start_summary.clone(),
            }));
            handle.emit(ReportEvent::FlopStarted {
                flop_index,
                board: board.clone(),
                completed_flops,
                total_flops,
                eta_seconds: eta_start,
                summary: start_summary,
            });

            // Build flop-specific config and run natively on the shared Rayon pool.
            let mut flop_cfg = base_cfg.clone();
            flop_cfg.board = board.clone();
            let lines = row.lines.clone();
            let save_solutions = row.save_solutions;
            let report_title = row.title.clone();
            let owner = row.user_id;
            let pool = self.0.jobs.pool();
            let data_dir = self.0.jobs.data_dir().to_path_buf();
            let cancel = handle.cancel.clone();
            let handle_for_cb = handle.clone();
            let board_for_cb = board.clone();

            let flop_t0 = Instant::now();
            let outcome = tokio::task::spawn_blocking(move || {
                pool.install(|| {
                    solve_one_flop(
                        &flop_cfg,
                        storage,
                        &lines,
                        save_solutions,
                        owner,
                        &report_title,
                        &data_dir,
                        &cancel,
                        |iter, expl_pct| {
                            let summary = format_progress_summary(
                                flop_num,
                                total_flops,
                                &board_for_cb,
                                Some(expl_pct),
                                eta_start,
                            );
                            handle_for_cb.set_live(Some(ReportLiveProgress {
                                flop_index: Some(flop_index),
                                board: Some(board_for_cb.clone()),
                                iteration: Some(iter),
                                exploitability_pct_of_pot: Some(expl_pct),
                                completed_flops,
                                failed_flops,
                                total_flops,
                                eta_seconds: eta_start,
                                summary: summary.clone(),
                            }));
                            handle_for_cb.emit(ReportEvent::FlopProgress {
                                flop_index,
                                board: board_for_cb.clone(),
                                iteration: iter,
                                exploitability_pct_of_pot: expl_pct,
                                completed_flops,
                                total_flops,
                                eta_seconds: eta_start,
                                summary,
                            });
                        },
                    )
                })
            })
            .await
            .unwrap_or_else(|e| Err(format!("flop solver task panicked: {e}")));

            // Release slot before DB writes so another solve can start right away.
            drop(_slot);

            match outcome {
                Ok(FlopSolveOutcome::Interrupted) => {
                    // Reset this in-flight flop back to pending so Pause/Resume or Restart replays it cleanly.
                    let _ = sqlx::query(
                        "UPDATE report_flops SET status = 'pending', started_at = NULL \
                         WHERE report_id = $1 AND flop_index = $2",
                    )
                    .bind(report_id)
                    .bind(flop.flop_index)
                    .execute(&self.0.db)
                    .await;
                    if self.check_stop(report_id, &handle, completed_flops, total_flops).await {
                        return;
                    }
                    // Shutdown without explicit pause/cancel: leave report 'running' for auto-resume on boot.
                    handle.set_live(None);
                    return;
                }
                Ok(FlopSolveOutcome::Completed { metrics, wall_seconds, solution_record }) => {
                    let mut saved_solution_id = None;
                    if let Some(rec) = solution_record {
                        let sol_id = rec.id;
                        match store::register_solution(
                            &self.0.db,
                            self.0.jobs.data_dir(),
                            *rec,
                            user_quota_bytes,
                            self.0.jobs.limits().checkpoint_ttl_secs,
                            self.0.jobs.limits().max_checkpoint_disk_bytes,
                        )
                        .await
                        {
                            Ok(_) => saved_solution_id = Some(sol_id),
                            Err(e) => {
                                tracing::warn!(
                                    report = %report_id,
                                    board = %board,
                                    error = %e,
                                    "could not register drill-down .fpsol (metrics still saved)"
                                );
                            }
                        }
                    }

                    let metrics_json = match serde_json::to_value(&metrics) {
                        Ok(v) => v,
                        Err(e) => {
                            self.mark_failed(report_id, &handle, format!("serialize flop metrics: {e}")).await;
                            return;
                        }
                    };

                    completed_flops += 1;
                    elapsed_ms += flop_t0.elapsed().as_millis() as i64;

                    let mut tx = match self.0.db.begin().await {
                        Ok(t) => t,
                        Err(e) => {
                            self.mark_failed(
                                report_id,
                                &handle,
                                format!("database error saving flop ({})", crate::error::db_error_kind(&e)),
                            )
                            .await;
                            return;
                        }
                    };
                    let res1 = sqlx::query(
                        "UPDATE report_flops SET status = 'completed', iterations = $3, exploitability_chips = $4, \
                         exploitability_pct = $5, wall_seconds = $6, solution_id = $7, metrics = $8, error = NULL, \
                         finished_at = now() WHERE report_id = $1 AND flop_index = $2",
                    )
                    .bind(report_id)
                    .bind(flop.flop_index)
                    .bind(metrics.iterations as i64)
                    .bind(metrics.exploitability_chips)
                    .bind(metrics.exploitability_pct_of_pot)
                    .bind(wall_seconds)
                    .bind(saved_solution_id)
                    .bind(&metrics_json)
                    .execute(&mut *tx)
                    .await;

                    let res2 = sqlx::query(
                        "UPDATE reports SET completed_flops = $2, elapsed_ms = $3, updated_at = now() WHERE id = $1",
                    )
                    .bind(report_id)
                    .bind(completed_flops as i32)
                    .bind(elapsed_ms)
                    .execute(&mut *tx)
                    .await;

                    if let (Ok(_), Ok(_)) = (res1, res2) {
                        if let Err(e) = tx.commit().await {
                            tracing::error!(report = %report_id, kind = crate::error::db_error_kind(&e), "commit flop failed");
                        }
                    } else {
                        tracing::error!(report = %report_id, board = %board, "failed to persist completed flop");
                    }

                    let eta_after =
                        estimate_eta_seconds(completed_flops, failed_flops, total_flops, elapsed_ms, est_total_secs);
                    let done_summary = format_progress_summary(
                        completed_flops,
                        total_flops,
                        &board,
                        Some(metrics.exploitability_pct_of_pot),
                        eta_after,
                    );
                    handle.set_live(Some(ReportLiveProgress {
                        flop_index: Some(flop_index),
                        board: Some(board.clone()),
                        iteration: Some(metrics.iterations),
                        exploitability_pct_of_pot: Some(metrics.exploitability_pct_of_pot),
                        completed_flops,
                        failed_flops,
                        total_flops,
                        eta_seconds: eta_after,
                        summary: done_summary.clone(),
                    }));
                    handle.emit(ReportEvent::FlopCompleted {
                        flop_index,
                        board,
                        completed_flops,
                        total_flops,
                        iterations: metrics.iterations,
                        exploitability_pct_of_pot: metrics.exploitability_pct_of_pot,
                        wall_seconds,
                        solution_id: saved_solution_id,
                        eta_seconds: eta_after,
                        summary: done_summary,
                    });
                }
                Err(err) => {
                    failed_flops += 1;
                    elapsed_ms += flop_t0.elapsed().as_millis() as i64;
                    let _ = sqlx::query(
                        "UPDATE report_flops SET status = 'failed', error = $3, finished_at = now() \
                         WHERE report_id = $1 AND flop_index = $2",
                    )
                    .bind(report_id)
                    .bind(flop.flop_index)
                    .bind(&err)
                    .execute(&self.0.db)
                    .await;
                    let _ = sqlx::query(
                        "UPDATE reports SET failed_flops = $2, elapsed_ms = $3, updated_at = now() WHERE id = $1",
                    )
                    .bind(report_id)
                    .bind(failed_flops as i32)
                    .bind(elapsed_ms)
                    .execute(&self.0.db)
                    .await;
                    handle.emit(ReportEvent::FlopFailed {
                        flop_index,
                        board,
                        error: err,
                        completed_flops,
                        failed_flops,
                        total_flops,
                    });
                }
            }
        }
    }

    async fn check_stop(
        &self,
        report_id: Uuid,
        handle: &ActiveReportHandle,
        completed_flops: usize,
        total_flops: usize,
    ) -> bool {
        if self.0.shutting_down.load(Ordering::SeqCst) || handle.reason() == StopReason::Shutdown {
            handle.set_live(None);
            return true;
        }
        match handle.reason() {
            StopReason::None => false,
            StopReason::Pause => {
                let now = Utc::now();
                let _ =
                    sqlx::query("UPDATE reports SET status = 'paused', paused_at = $2, updated_at = $2 WHERE id = $1")
                        .bind(report_id)
                        .bind(now)
                        .execute(&self.0.db)
                        .await;
                handle.set_live(None);
                handle.emit(ReportEvent::Paused { paused_at: now, completed_flops, total_flops });
                true
            }
            StopReason::Cancel => {
                let now = Utc::now();
                let _ = sqlx::query(
                    "UPDATE reports SET status = 'cancelled', finished_at = $2, updated_at = $2 WHERE id = $1",
                )
                .bind(report_id)
                .bind(now)
                .execute(&self.0.db)
                .await;
                handle.set_live(None);
                handle.emit(ReportEvent::Cancelled { finished_at: now, completed_flops, total_flops });
                true
            }
            StopReason::Shutdown => {
                handle.set_live(None);
                true
            }
        }
    }

    async fn mark_failed(&self, report_id: Uuid, handle: &ActiveReportHandle, error: String) {
        let now = Utc::now();
        let _ = sqlx::query(
            "UPDATE reports SET status = 'failed', error = $2, finished_at = $3, updated_at = $3 WHERE id = $1",
        )
        .bind(report_id)
        .bind(&error)
        .bind(now)
        .execute(&self.0.db)
        .await;
        handle.set_live(None);
        handle.emit(ReportEvent::Failed { error, finished_at: now });
    }
}

enum FlopSolveOutcome {
    Interrupted,
    Completed { metrics: Box<FlopReportMetrics>, wall_seconds: f64, solution_record: Option<Box<NewSolutionRecord>> },
}

#[allow(clippy::too_many_arguments)]
fn solve_one_flop(
    cfg: &SolveConfig,
    storage: Storage,
    lines: &[String],
    save_solutions: bool,
    owner: Option<Uuid>,
    report_title: &str,
    data_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, f32),
) -> Result<FlopSolveOutcome, String> {
    if cancel.load(Ordering::SeqCst) {
        return Ok(FlopSolveOutcome::Interrupted);
    }
    let game = NlheGame::new(cfg)?;
    let mut solver = Solver::new_with_storage(game, storage.mode());
    solver.set_stochastic_rounding(matches!(solver.storage_mode(), engine::cfr::StorageMode::I16));
    let params = DcfrParams::from_config(cfg);
    let report_every = cfg.max_iterations.clamp(1, 25);
    let started = Instant::now();

    let outcome = solver.run_with_cancel(
        cfg.max_iterations,
        &params,
        report_every,
        Some(cfg.target_exploitability),
        cancel,
        |p| on_progress(p.iteration, p.exploitability_pct_of_pot),
    );
    if outcome.cancelled {
        return Ok(FlopSolveOutcome::Interrupted);
    }

    let wall_seconds = started.elapsed().as_secs_f64();
    let sol = Solution::from_solver(&solver, wall_seconds);
    drop(solver);

    let mut solution_record = None;
    if save_solutions {
        let solution_id = Uuid::new_v4();
        let fpsol = sol.to_fpsol_bytes()?;
        let file_bytes = fpsol.len() as u64;
        write_atomic(&data_dir.join("solutions"), &format!("{solution_id}.fpsol"), &fpsol)?;
        let board = engine::cards::cards_to_string(&cfg.board_cards()?);
        let has_locks = !cfg.locks.is_empty();
        let mut tags = vec!["report".to_string()];
        if has_locks {
            tags.push("locked".to_string());
        }
        let mut title = format!("{report_title} · {board}");
        if title.chars().count() > 120 {
            title = title.chars().take(120).collect();
        }
        solution_record = Some(NewSolutionRecord {
            id: solution_id,
            user_id: owner,
            title,
            notes: format!("Generated as part of aggregate flop report \"{report_title}\"."),
            tags,
            street: "flop".to_string(),
            board,
            pot: cfg.starting_pot,
            effective_stack: cfg.effective_stack,
            payoff_unit: sol.meta.payoff_unit.clone(),
            iterations: sol.meta.iterations,
            exploitability_chips: sol.meta.exploitability_chips,
            exploitability_pct: sol.meta.exploitability_pct_of_pot,
            root_evs: sol.meta.root_evs.zero_sum,
            node_count: sol.node_count,
            has_locks,
            storage_mode: storage,
            file_bytes,
            checkpoint_bytes: 0,
            parent_solution_id: None,
        });
    }

    let view = SolutionView::new(sol)?;
    let metrics = extract_flop_metrics(&view, lines)?;

    Ok(FlopSolveOutcome::Completed {
        metrics: Box::new(metrics),
        wall_seconds,
        solution_record: solution_record.map(Box::new),
    })
}

/// Conservative wall-time estimate (seconds) for one flop solve on `threads` cores.
pub fn estimate_flop_seconds(strategy_entries: usize, max_iterations: u64, target_pct: f64, threads: usize) -> f64 {
    // Typical DCFR iteration count to hit common exploitability targets (calibrated from docs/benchmarks.md).
    let expected_iters = if target_pct >= 0.8 {
        150u64
    } else if target_pct >= 0.45 {
        250u64
    } else if target_pct >= 0.25 {
        325u64
    } else {
        450u64
    }
    .min(max_iterations.max(1));

    // Conservative throughput (~25M strategy entries/sec/core on shared-host CPU).
    let throughput = 25_000_000.0 * (threads.max(1) as f64);
    let cfr_secs = (strategy_entries as f64 * expected_iters as f64) / throughput;
    (cfr_secs + 0.15).max(0.05)
}

pub fn metric_name_for(cfg: &SolveConfig) -> &'static str {
    metric_for(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_summary_formats_cleanly() {
        assert_eq!(
            format_progress_summary(18, 47, "As Kd 7h", Some(0.271), Some(252.0)),
            "flop 18/47 · As Kd 7h · 0.27% pot · ETA 4m 12s"
        );
        assert_eq!(
            format_progress_summary(1, 25, "Ac Kc 2d", None, Some(45.2)),
            "flop 1/25 · Ac Kc 2d · solving · ETA 45s"
        );
        assert_eq!(
            format_progress_summary(2, 184, "7c 5d 2h", Some(0.41), Some(4320.0)),
            "flop 2/184 · 7c 5d 2h · 0.41% pot · ETA 1h 12m"
        );
    }
}
