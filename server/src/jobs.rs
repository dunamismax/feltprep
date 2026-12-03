//! The bounded solve queue.
//!
//! Every solve runs on one dedicated Rayon pool (`FELTPREP_THREADS`), entered from a
//! Tokio blocking thread, so CFR iterations and best-response walks never occupy the
//! async runtime that serves HTTP and SSE. Admission is FIFO and gated on two budgets:
//! at most `max_concurrent_solves` running, and their combined estimated working sets
//! within `max_solve_mem_bytes`. A job whose own estimate exceeds the budget is refused
//! at submission (`422`), so the queue head can always eventually start.
//!
//! A finished (or cancelled-after-progress) job writes its average strategy as an
//! `.fpsol` archive and its accumulators as an `.fpckpt` checkpoint, both atomically
//! (temp file, `sync_all`, `rename`), before its row is marked done. "Solve Deeper"
//! resumes from that checkpoint bit-identically.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use engine::cfr::{DcfrParams, SolveProgress, Solver, StorageMode};
use engine::checkpoint::{decode_checkpoint, encode_solver_checkpoint};
use engine::config::{SolveConfig, Street};
use engine::nlhe::NlheGame;
use engine::query::TreeStats;
use engine::solution::Solution;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tokio::sync::{broadcast, Notify};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

/// Most progress points kept per job; past this the history is thinned 2:1 so a long
/// solve's convergence curve keeps its whole shape at bounded memory.
const MAX_PROGRESS_POINTS: usize = 1024;

/// Regret/strategy storage, as the API spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Storage {
    F32,
    I16,
}

impl Storage {
    pub fn mode(self) -> StorageMode {
        match self {
            Storage::F32 => StorageMode::F32,
            Storage::I16 => StorageMode::I16,
        }
    }
    pub fn from_mode(m: StorageMode) -> Storage {
        match m {
            StorageMode::F32 => Storage::F32,
            StorageMode::I16 => Storage::I16,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Storage::F32 => "f32",
            Storage::I16 => "i16",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Cancelled,
    Failed,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Completed => "completed",
            JobStatus::Cancelled => "cancelled",
            JobStatus::Failed => "failed",
        }
    }
    pub fn parse(s: &str) -> Option<JobStatus> {
        Some(match s {
            "queued" => JobStatus::Queued,
            "running" => JobStatus::Running,
            "completed" => JobStatus::Completed,
            "cancelled" => JobStatus::Cancelled,
            "failed" => JobStatus::Failed,
            _ => return None,
        })
    }
    pub fn is_terminal(self) -> bool {
        matches!(self, JobStatus::Completed | JobStatus::Cancelled | JobStatus::Failed)
    }
}

/// The headline convergence metric's name: exploitability for zero-sum chip solves,
/// NashConv for general-sum tournament (ICM) solves. Never interchangeable (D-1).
pub fn metric_for(cfg: &SolveConfig) -> &'static str {
    if cfg.tournament.is_some() {
        "nashconv"
    } else {
        "exploitability"
    }
}

pub fn payoff_unit_for(cfg: &SolveConfig) -> &'static str {
    if cfg.tournament.is_some() {
        "cste"
    } else {
        "chips"
    }
}

pub fn street_name(s: Street) -> &'static str {
    match s {
        Street::Flop => "flop",
        Street::Turn => "turn",
        Street::River => "river",
    }
}

/// One measured convergence point, all figures from `engine::br` (D-1).
#[derive(Clone, Debug, Serialize)]
pub struct ProgressView {
    pub iteration: u64,
    pub elapsed_ms: u64,
    pub exploitability_chips: f32,
    pub exploitability_pct_of_pot: f32,
    pub gain: [f32; 2],
    pub root_evs: [f32; 2],
}

impl From<SolveProgress> for ProgressView {
    fn from(p: SolveProgress) -> Self {
        ProgressView {
            iteration: p.iteration,
            elapsed_ms: p.elapsed_ms,
            exploitability_chips: p.exploitability_chips,
            exploitability_pct_of_pot: p.exploitability_pct_of_pot,
            gain: p.gain,
            root_evs: p.root_evs,
        }
    }
}

/// What a finished or snapshotted job produced.
#[derive(Clone, Debug, Serialize)]
pub struct ResultView {
    pub solution_id: Uuid,
    pub iterations: u64,
    pub exploitability_chips: f32,
    pub exploitability_pct_of_pot: f32,
    pub gain: [f32; 2],
    pub root_evs: [f32; 2],
    pub wall_seconds: f64,
    pub reached_target: bool,
    pub file_bytes: u64,
}

/// Server-sent job events. Each SSE message's `event:` name is the `type` field.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobEvent {
    Queued { position: usize },
    Started { started_at: DateTime<Utc> },
    Progress(ProgressView),
    Completed { result: ResultView },
    Cancelled { result: Option<ResultView> },
    Failed { error: String },
}

impl JobEvent {
    pub fn name(&self) -> &'static str {
        match self {
            JobEvent::Queued { .. } => "queued",
            JobEvent::Started { .. } => "started",
            JobEvent::Progress(_) => "progress",
            JobEvent::Completed { .. } => "completed",
            JobEvent::Cancelled { .. } => "cancelled",
            JobEvent::Failed { .. } => "failed",
        }
    }
    pub fn is_terminal(&self) -> bool {
        matches!(self, JobEvent::Completed { .. } | JobEvent::Cancelled { .. } | JobEvent::Failed { .. })
    }
}

#[derive(Clone, Debug)]
pub enum JobKind {
    Solve,
    /// "Solve Deeper": continue from `parent`'s checkpoint.
    Resume {
        parent: Uuid,
    },
}

/// A job as the API reports it.
#[derive(Clone, Debug, Serialize)]
pub struct JobView {
    pub id: Uuid,
    pub kind: &'static str,
    pub status: JobStatus,
    pub street: String,
    pub board: String,
    pub storage: Storage,
    pub payoff_unit: &'static str,
    pub metric: &'static str,
    pub estimated_bytes: u64,
    pub queue_position: Option<usize>,
    pub parent_solution_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub latest: Option<ProgressView>,
    pub progress: Vec<ProgressView>,
    pub result: Option<ResultView>,
    pub error: Option<String>,
    pub events_url: String,
}

#[derive(Debug)]
struct Live {
    status: JobStatus,
    queue_position: Option<usize>,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    progress: Vec<ProgressView>,
    result: Option<ResultView>,
    error: Option<String>,
}

/// A submitted solve.
pub struct Job {
    pub id: Uuid,
    pub owner: Option<Uuid>,
    pub user_quota_bytes: u64,
    pub kind: JobKind,
    pub parent_solution_id: Option<Uuid>,
    pub title: Option<String>,
    pub config: SolveConfig,
    pub storage: Storage,
    pub report_every: u64,
    /// Iterations this job may add (the whole solve, or the resume increment).
    pub iterations_budget: u64,
    pub estimated_bytes: u64,
    pub created_at: DateTime<Utc>,
    cancel: AtomicBool,
    live: Mutex<Live>,
    tx: broadcast::Sender<JobEvent>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Job {
    pub fn status(&self) -> JobStatus {
        lock(&self.live).status
    }

    pub fn view(&self) -> JobView {
        let live = lock(&self.live);
        self.view_locked(&live)
    }

    fn view_locked(&self, live: &Live) -> JobView {
        JobView {
            id: self.id,
            kind: match self.kind {
                JobKind::Solve => "solve",
                JobKind::Resume { .. } => "resume",
            },
            status: live.status,
            street: self.config.starting_street().map(street_name).unwrap_or("unknown").to_string(),
            board: self.config.board.clone(),
            storage: self.storage,
            payoff_unit: payoff_unit_for(&self.config),
            metric: metric_for(&self.config),
            estimated_bytes: self.estimated_bytes,
            queue_position: live.queue_position,
            parent_solution_id: match self.kind {
                JobKind::Resume { parent } => Some(parent),
                JobKind::Solve => self.parent_solution_id,
            },
            created_at: self.created_at,
            started_at: live.started_at,
            finished_at: live.finished_at,
            latest: live.progress.last().cloned(),
            progress: live.progress.clone(),
            result: live.result.clone(),
            error: live.error.clone(),
            events_url: format!("/api/v1/solves/{}/events", self.id),
        }
    }

    /// The current state plus a receiver for every later event, taken atomically so
    /// an SSE subscriber can never miss an event between snapshot and stream.
    pub fn subscribe(&self) -> (JobView, broadcast::Receiver<JobEvent>) {
        let live = lock(&self.live);
        let rx = self.tx.subscribe();
        (self.view_locked(&live), rx)
    }

    fn emit(&self, live: &mut Live, ev: JobEvent) {
        match &ev {
            JobEvent::Queued { position } => live.queue_position = Some(*position),
            JobEvent::Started { started_at } => {
                live.status = JobStatus::Running;
                live.queue_position = None;
                live.started_at = Some(*started_at);
            }
            JobEvent::Progress(p) => {
                if live.progress.len() >= MAX_PROGRESS_POINTS {
                    let mut i = 0;
                    live.progress.retain(|_| {
                        i += 1;
                        i % 2 == 1
                    });
                }
                live.progress.push(p.clone());
            }
            JobEvent::Completed { result } => {
                live.status = JobStatus::Completed;
                live.result = Some(result.clone());
            }
            JobEvent::Cancelled { result } => {
                live.status = JobStatus::Cancelled;
                live.queue_position = None;
                live.result = result.clone();
            }
            JobEvent::Failed { error } => {
                live.status = JobStatus::Failed;
                live.error = Some(error.clone());
            }
        }
        if ev.is_terminal() {
            live.finished_at = Some(Utc::now());
        }
        // No receivers is fine: nobody is watching this job right now.
        let _ = self.tx.send(ev);
    }

    fn send(&self, ev: JobEvent) {
        let mut live = lock(&self.live);
        self.emit(&mut live, ev);
    }
}

/// Estimated peak working set for running `stats` in `storage`: solver arrays and
/// chance maps, plus the average-strategy copy `Solution::from_solver` makes and the
/// `.fpsol` encode buffers. A resume also holds the decoded checkpoint while the
/// fresh solver is built.
pub fn admission_bytes(stats: &TreeStats, storage: Storage, resume: bool) -> u64 {
    let (total, arrays) = match storage {
        Storage::F32 => (stats.f32_total_bytes, stats.f32_storage_bytes),
        Storage::I16 => (stats.i16_total_bytes, stats.i16_storage_bytes),
    };
    let mut bytes = total as u64 + 2 * stats.solution_strategy_bytes as u64;
    if resume {
        bytes += 2 * arrays as u64;
    }
    bytes
}

/// Everything needed to enqueue a job.
pub struct NewJob {
    pub owner: Option<Uuid>,
    pub user_quota_bytes: u64,
    pub kind: JobKind,
    pub parent_solution_id: Option<Uuid>,
    pub title: Option<String>,
    pub config: SolveConfig,
    pub storage: Storage,
    pub report_every: u64,
    pub iterations_budget: u64,
    pub estimated_bytes: u64,
}

pub struct Limits {
    pub max_solve_mem_bytes: u64,
    pub max_concurrent_solves: usize,
    pub max_queue_len: usize,
    pub retention: Duration,
    pub user_storage_bytes: u64,
    pub checkpoint_ttl_secs: u64,
    pub max_checkpoint_disk_bytes: u64,
}

#[derive(Default)]
struct Sched {
    jobs: HashMap<Uuid, Arc<Job>>,
    queue: VecDeque<Uuid>,
    running: usize,
    reserved_bytes: u64,
}

struct Inner {
    db: PgPool,
    data_dir: PathBuf,
    pool: Arc<rayon::ThreadPool>,
    limits: Limits,
    accepting: AtomicBool,
    sched: Mutex<Sched>,
    idle: Notify,
}

/// Snapshot of queue occupancy for `/healthz`.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct QueueStats {
    pub active_solves: usize,
    pub queued_solves: usize,
    pub reserved_bytes: u64,
}

#[derive(Clone)]
pub struct JobManager(Arc<Inner>);

/// RAII reservation of one solve slot and its estimated memory budget on [`JobManager`].
pub struct ComputeSlotGuard {
    mgr: JobManager,
    reserved_bytes: u64,
}

impl Drop for ComputeSlotGuard {
    fn drop(&mut self) {
        {
            let mut s = lock(&self.mgr.0.sched);
            s.running = s.running.saturating_sub(1);
            s.reserved_bytes = s.reserved_bytes.saturating_sub(self.reserved_bytes);
        }
        self.mgr.0.idle.notify_waiters();
        self.mgr.schedule();
    }
}

impl JobManager {
    pub fn new(db: PgPool, data_dir: PathBuf, threads: usize, limits: Limits, accepting: bool) -> Result<Self, String> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("feltprep-solve-{i}"))
            .build()
            .map_err(|e| format!("cannot build solver thread pool: {e}"))?;
        Ok(JobManager(Arc::new(Inner {
            db,
            data_dir,
            pool: Arc::new(pool),
            limits,
            accepting: AtomicBool::new(accepting),
            sched: Mutex::new(Sched::default()),
            idle: Notify::new(),
        })))
    }

    pub fn limits(&self) -> &Limits {
        &self.0.limits
    }

    pub fn pool(&self) -> Arc<rayon::ThreadPool> {
        self.0.pool.clone()
    }

    pub fn data_dir(&self) -> &Path {
        &self.0.data_dir
    }

    /// Acquires one solve slot and reserves `estimated_bytes` inside the shared single-solve
    /// memory/concurrency budget. Used by `ReportRunner` so multi-flop batch solving never
    /// overlaps interactive solves or exceeds `FELTPREP_MAX_SOLVE_MEM_MB` (D-8).
    ///
    /// Interactive queued solves (`s.queue`) get priority between flops of a report.
    /// Returns `None` if `cancel` flips or the server stops accepting work before a slot opens.
    pub async fn acquire_compute_slot(&self, estimated_bytes: u64, cancel: &AtomicBool) -> Option<ComputeSlotGuard> {
        loop {
            if cancel.load(Ordering::SeqCst) || !self.is_accepting() {
                return None;
            }
            let notified = self.0.idle.notified();
            {
                let mut s = lock(&self.0.sched);
                let limits = &self.0.limits;
                if s.queue.is_empty()
                    && s.running < limits.max_concurrent_solves
                    && s.reserved_bytes + estimated_bytes <= limits.max_solve_mem_bytes
                {
                    s.running += 1;
                    s.reserved_bytes += estimated_bytes;
                    return Some(ComputeSlotGuard { mgr: self.clone(), reserved_bytes: estimated_bytes });
                }
            }
            let _ = tokio::time::timeout(Duration::from_millis(100), notified).await;
        }
    }

    pub fn solutions_dir(&self) -> PathBuf {
        self.0.data_dir.join("solutions")
    }

    pub fn checkpoints_dir(&self) -> PathBuf {
        self.0.data_dir.join("checkpoints")
    }

    /// Creates the storage directories.
    pub fn prepare_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(self.solutions_dir())?;
        std::fs::create_dir_all(self.checkpoints_dir())
    }

    pub fn stats(&self) -> QueueStats {
        let s = lock(&self.0.sched);
        QueueStats { active_solves: s.running, queued_solves: s.queue.len(), reserved_bytes: s.reserved_bytes }
    }

    pub fn is_accepting(&self) -> bool {
        self.0.accepting.load(Ordering::SeqCst)
    }

    /// Marks rows a previous process left `queued` or `running` as failed. Never
    /// called in candidate mode.
    pub async fn reconcile_interrupted(db: &PgPool) -> Result<u64, sqlx::Error> {
        let r = sqlx::query(
            "UPDATE solve_jobs SET status = 'failed', error = 'interrupted by a server restart', \
             finished_at = now() WHERE status IN ('queued', 'running')",
        )
        .execute(db)
        .await?;
        Ok(r.rows_affected())
    }

    /// A job still held in memory, if `owner` may see it.
    pub fn get(&self, id: Uuid, owner: Option<Uuid>) -> Option<Arc<Job>> {
        let s = lock(&self.0.sched);
        s.jobs.get(&id).filter(|j| j.owner == owner).cloned()
    }

    /// Admits a job: refuses it when it alone exceeds the memory budget (`422`) or the
    /// queue is full (`429`), otherwise records it and starts it as soon as it fits.
    pub async fn submit(&self, new: NewJob) -> ApiResult<Arc<Job>> {
        if !self.is_accepting() {
            return Err(ApiError::unavailable("not_accepting", "this server is not accepting solves right now"));
        }
        let limits = &self.0.limits;
        if new.estimated_bytes > limits.max_solve_mem_bytes {
            return Err(memory_error(new.estimated_bytes, limits.max_solve_mem_bytes));
        }
        self.sweep();

        let (tx, _) = broadcast::channel(256);
        let job = Arc::new(Job {
            id: Uuid::new_v4(),
            owner: new.owner,
            user_quota_bytes: new.user_quota_bytes,
            kind: new.kind,
            parent_solution_id: new.parent_solution_id,
            title: new.title,
            config: new.config,
            storage: new.storage,
            report_every: new.report_every,
            iterations_budget: new.iterations_budget,
            estimated_bytes: new.estimated_bytes,
            created_at: Utc::now(),
            cancel: AtomicBool::new(false),
            live: Mutex::new(Live {
                status: JobStatus::Queued,
                queue_position: None,
                started_at: None,
                finished_at: None,
                progress: Vec::new(),
                result: None,
                error: None,
            }),
            tx,
        });

        // Record the row first so the runner's later UPDATEs always find it; undo it
        // if admission then refuses the job.
        let street = job.config.starting_street().map(street_name).map_err(ApiError::invalid_config)?;
        let config_json = serde_json::to_value(&job.config).map_err(|e| ApiError::internal("serialize config", e))?;
        sqlx::query(
            "INSERT INTO solve_jobs (id, user_id, kind, parent_solution_id, status, street, board, storage_mode, \
             payoff_unit, config, estimated_bytes, created_at) VALUES ($1, $2, $3, $4, 'queued', $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(job.id)
        .bind(job.owner)
        .bind(match job.kind {
            JobKind::Solve => "solve",
            JobKind::Resume { .. } => "resume",
        })
        .bind(match job.kind {
            JobKind::Resume { parent } => Some(parent),
            JobKind::Solve => job.parent_solution_id,
        })
        .bind(street)
        .bind(&job.config.board)
        .bind(job.storage.as_str())
        .bind(payoff_unit_for(&job.config))
        .bind(config_json)
        .bind(job.estimated_bytes as i64)
        .bind(job.created_at)
        .execute(&self.0.db)
        .await
        .map_err(ApiError::db)?;

        let admitted = {
            let mut s = lock(&self.0.sched);
            let starts_now = s.queue.is_empty()
                && s.running < limits.max_concurrent_solves
                && s.reserved_bytes + job.estimated_bytes <= limits.max_solve_mem_bytes;
            if !starts_now && s.queue.len() >= limits.max_queue_len {
                false
            } else {
                s.jobs.insert(job.id, job.clone());
                s.queue.push_back(job.id);
                true
            }
        };
        if !admitted {
            sqlx::query("DELETE FROM solve_jobs WHERE id = $1")
                .bind(job.id)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?;
            return Err(ApiError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "queue_full",
                "the solve queue is full; try again when a running solve finishes",
            )
            .with_details(serde_json::json!({ "max_queue_len": limits.max_queue_len })));
        }
        self.schedule();
        Ok(job)
    }

    /// Starts every queue-head job that fits, FIFO, then republishes queue positions.
    fn schedule(&self) {
        let mut to_start = Vec::new();
        let mut positions = Vec::new();
        {
            let mut s = lock(&self.0.sched);
            let limits = &self.0.limits;
            while let Some(&id) = s.queue.front() {
                let Some(job) = s.jobs.get(&id).cloned() else {
                    s.queue.pop_front();
                    continue;
                };
                if s.running >= limits.max_concurrent_solves
                    || s.reserved_bytes + job.estimated_bytes > limits.max_solve_mem_bytes
                {
                    break;
                }
                s.queue.pop_front();
                s.running += 1;
                s.reserved_bytes += job.estimated_bytes;
                to_start.push(job);
            }
            for (i, id) in s.queue.iter().enumerate() {
                if let Some(j) = s.jobs.get(id) {
                    positions.push((j.clone(), i + 1));
                }
            }
        }
        for (job, pos) in positions {
            let mut live = lock(&job.live);
            if live.queue_position != Some(pos) {
                job.emit(&mut live, JobEvent::Queued { position: pos });
            }
        }
        for job in to_start {
            let mgr = self.clone();
            tokio::spawn(async move { mgr.run(job).await });
        }
    }

    async fn run(&self, job: Arc<Job>) {
        let started_at = Utc::now();
        job.send(JobEvent::Started { started_at });
        if let Err(e) = sqlx::query("UPDATE solve_jobs SET status = 'running', started_at = $2 WHERE id = $1")
            .bind(job.id)
            .bind(started_at)
            .execute(&self.0.db)
            .await
        {
            tracing::warn!(job = %job.id, kind = crate::error::db_error_kind(&e), "could not mark job running");
        }

        let pool = self.0.pool.clone();
        let data_dir = self.0.data_dir.clone();
        let worker = job.clone();
        let outcome = tokio::task::spawn_blocking(move || pool.install(|| execute(&worker, &data_dir)))
            .await
            .unwrap_or_else(|e| Err(format!("solver task panicked: {}", panic_message(e))));

        let (event, status, result, error) = match outcome {
            Ok(Executed { cancelled: false, result: Some(r), record: Some(rec) }) => {
                match crate::store::register_solution(
                    &self.0.db,
                    &self.0.data_dir,
                    rec,
                    job.user_quota_bytes,
                    self.0.limits.checkpoint_ttl_secs,
                    self.0.limits.max_checkpoint_disk_bytes,
                )
                .await
                {
                    Ok(_) => (JobEvent::Completed { result: r.clone() }, JobStatus::Completed, Some(r), None),
                    Err(e) => {
                        tracing::warn!(job = %job.id, error = %e, "could not register completed solution");
                        (JobEvent::Failed { error: e.clone() }, JobStatus::Failed, None, Some(e))
                    }
                }
            }
            Ok(Executed { cancelled: true, result: Some(r), record: Some(rec) }) => {
                match crate::store::register_solution(
                    &self.0.db,
                    &self.0.data_dir,
                    rec,
                    job.user_quota_bytes,
                    self.0.limits.checkpoint_ttl_secs,
                    self.0.limits.max_checkpoint_disk_bytes,
                )
                .await
                {
                    Ok(_) => (JobEvent::Cancelled { result: Some(r.clone()) }, JobStatus::Cancelled, Some(r), None),
                    Err(e) => {
                        tracing::warn!(job = %job.id, error = %e, "could not register cancelled snapshot");
                        (JobEvent::Cancelled { result: None }, JobStatus::Cancelled, None, None)
                    }
                }
            }
            Ok(Executed { cancelled: true, result: None, .. }) => {
                (JobEvent::Cancelled { result: None }, JobStatus::Cancelled, None, None)
            }
            Ok(Executed { cancelled: false, .. }) => {
                let e = "solve finished without a result".to_string();
                (JobEvent::Failed { error: e.clone() }, JobStatus::Failed, None, Some(e))
            }
            Ok(Executed { cancelled: true, .. }) => {
                (JobEvent::Cancelled { result: None }, JobStatus::Cancelled, None, None)
            }
            Err(e) => {
                tracing::warn!(job = %job.id, error = %e, "solve failed");
                (JobEvent::Failed { error: e.clone() }, JobStatus::Failed, None, Some(e))
            }
        };

        if let Err(e) = sqlx::query(
            "UPDATE solve_jobs SET status = $2, iterations = $3, exploitability_pct = $4, result_solution_id = $5, \
             error = $6, finished_at = now() WHERE id = $1",
        )
        .bind(job.id)
        .bind(status.as_str())
        .bind(result.as_ref().map(|r| r.iterations as i64).unwrap_or(0))
        .bind(result.as_ref().map(|r| r.exploitability_pct_of_pot))
        .bind(result.as_ref().map(|r| r.solution_id))
        .bind(error)
        .execute(&self.0.db)
        .await
        {
            tracing::error!(job = %job.id, kind = crate::error::db_error_kind(&e), "could not record job outcome");
        }

        // Publish only once the row is final, so a client reacting to the terminal
        // event always reads the finished row.
        job.send(event);
        {
            let mut s = lock(&self.0.sched);
            s.running -= 1;
            s.reserved_bytes -= job.estimated_bytes;
        }
        self.0.idle.notify_waiters();
        self.schedule();
    }

    /// Cancels a queued job at once, or signals a running one to stop at its next
    /// iteration boundary (it snapshots if it measured any progress).
    pub async fn cancel(&self, job: &Arc<Job>) -> ApiResult<()> {
        let was_queued = {
            let mut s = lock(&self.0.sched);
            let before = s.queue.len();
            s.queue.retain(|id| *id != job.id);
            s.queue.len() != before
        };
        job.cancel.store(true, Ordering::SeqCst);
        if was_queued {
            sqlx::query("UPDATE solve_jobs SET status = 'cancelled', finished_at = now() WHERE id = $1")
                .bind(job.id)
                .execute(&self.0.db)
                .await
                .map_err(ApiError::db)?;
            job.send(JobEvent::Cancelled { result: None });
            self.schedule();
        }
        Ok(())
    }

    /// Drops finished jobs older than the retention window from memory (their rows
    /// stay in PostgreSQL).
    pub fn sweep(&self) {
        let cutoff = Utc::now() - chrono::Duration::from_std(self.0.limits.retention).unwrap_or(chrono::TimeDelta::MAX);
        let mut s = lock(&self.0.sched);
        s.jobs.retain(|_, j| {
            let live = lock(&j.live);
            !(live.status.is_terminal() && live.finished_at.is_some_and(|t| t < cutoff))
        });
    }

    /// Enforces global checkpoint TTL and LRU disk cap. Never called in candidate mode.
    pub async fn prune_checkpoints(&self) {
        if let Err(e) = crate::store::prune_checkpoints_global(
            &self.0.db,
            &self.0.data_dir,
            self.0.limits.checkpoint_ttl_secs,
            self.0.limits.max_checkpoint_disk_bytes,
        )
        .await
        {
            tracing::warn!(error = %e.message, "periodic checkpoint prune failed");
        }
    }

    /// Stops accepting work, cancels everything, and waits (bounded) for running jobs
    /// to write their snapshots.
    pub async fn shutdown(&self, timeout: Duration) {
        self.0.accepting.store(false, Ordering::SeqCst);
        let jobs: Vec<Arc<Job>> = lock(&self.0.sched).jobs.values().cloned().collect();
        for j in &jobs {
            if !j.status().is_terminal() {
                let _ = self.cancel(j).await;
            }
        }
        let deadline = Instant::now() + timeout;
        loop {
            let notified = self.0.idle.notified();
            if self.stats().active_solves == 0 {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                tracing::warn!("shutdown timeout with solves still running");
                break;
            }
            let _ = tokio::time::timeout(left, notified).await;
        }
    }
}

pub fn memory_error(needed: u64, budget: u64) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
        "memory_budget_exceeded",
        format!(
            "this tree needs about {} MiB but the server's solve budget is {} MiB; reduce bet sizings or ranges, or choose i16 storage",
            needed.div_ceil(1 << 20),
            budget >> 20
        ),
    )
    .with_details(serde_json::json!({ "needed_bytes": needed, "budget_bytes": budget }))
}

fn panic_message(e: tokio::task::JoinError) -> String {
    match e.try_into_panic() {
        Ok(p) => p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown panic".into()),
        Err(e) => e.to_string(),
    }
}

struct Executed {
    cancelled: bool,
    result: Option<ResultView>,
    record: Option<crate::store::NewSolutionRecord>,
}

/// Runs the solve on the calling (Rayon pool) thread.
fn execute(job: &Job, data_dir: &Path) -> Result<Executed, String> {
    let cfg = &job.config;
    let game = NlheGame::new(cfg)?;
    let mut solver = match job.kind {
        JobKind::Solve => Solver::new_with_storage(game, job.storage.mode()),
        JobKind::Resume { parent } => {
            let path = data_dir.join("checkpoints").join(format!("{parent}.fpckpt"));
            let bytes = std::fs::read(&path)
                .map_err(|_| "the checkpoint for this solution is no longer available".to_string())?;
            let ckpt = decode_checkpoint(&bytes, job.estimated_bytes as usize)?;
            Solver::from_checkpoint(game, ckpt)?
        }
    };
    // Deterministic reproducible stochastic rounding eliminates the i16 quantization
    // stall floor on both ChipEV and Tournament ICM spots while remaining bit-identical
    // across thread counts and checkpoint resumes (P5.4).
    solver.set_stochastic_rounding(matches!(solver.storage_mode(), StorageMode::I16));
    let params = DcfrParams::from_config(cfg);
    let started = Instant::now();
    let outcome = solver.run_with_cancel(
        job.iterations_budget,
        &params,
        job.report_every,
        Some(cfg.target_exploitability),
        &job.cancel,
        |p| job.send(JobEvent::Progress(p.into())),
    );
    if outcome.cancelled && outcome.last_progress.is_none() {
        return Ok(Executed { cancelled: true, result: None, record: None });
    }

    // `from_solver` re-measures exploitability on the final profile, so the stored
    // figure is exact even when the run stopped between progress reports.
    let sol = Solution::from_solver(&solver, started.elapsed().as_secs_f64());
    let solution_id = Uuid::new_v4();
    let fpsol = sol.to_fpsol_bytes()?;
    let file_bytes = fpsol.len() as u64;
    write_atomic(&data_dir.join("solutions"), &format!("{solution_id}.fpsol"), &fpsol)?;
    drop(fpsol);
    let ckpt = encode_solver_checkpoint(&solver)?;
    let checkpoint_bytes = ckpt.len() as u64;
    write_atomic(&data_dir.join("checkpoints"), &format!("{solution_id}.fpckpt"), &ckpt)?;
    drop(ckpt);

    let board = engine::cards::cards_to_string(&cfg.board_cards()?);
    let street = street_name(cfg.starting_street()?).to_string();
    let is_resume = matches!(job.kind, JobKind::Resume { .. });
    let parent_solution_id = match job.kind {
        JobKind::Resume { parent } => Some(parent),
        JobKind::Solve => job.parent_solution_id,
    };
    let has_locks = !cfg.locks.is_empty();
    let title = job
        .title
        .clone()
        .unwrap_or_else(|| crate::store::default_title_with_flags(&street, &board, is_resume, has_locks));

    let record = crate::store::NewSolutionRecord {
        id: solution_id,
        user_id: job.owner,
        title,
        notes: String::new(),
        tags: if has_locks { vec!["locked".to_string()] } else { Vec::new() },
        street,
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
        storage_mode: job.storage,
        file_bytes,
        checkpoint_bytes,
        parent_solution_id,
    };

    let reached_target = (sol.meta.exploitability_pct_of_pot as f64) <= cfg.target_exploitability;
    Ok(Executed {
        cancelled: outcome.cancelled,
        result: Some(ResultView {
            solution_id,
            iterations: sol.meta.iterations,
            exploitability_chips: sol.meta.exploitability_chips,
            exploitability_pct_of_pot: sol.meta.exploitability_pct_of_pot,
            gain: sol.meta.gain,
            root_evs: sol.meta.root_evs.zero_sum,
            wall_seconds: sol.meta.wall_seconds,
            reached_target,
            file_bytes,
        }),
        record: Some(record),
    })
}

/// Writes `bytes` to `dir/name` so a crash never leaves a partial file: temp sibling,
/// `sync_all`, `rename`, then sync the directory entry.
pub fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create storage directory: {e}"))?;
    let tmp = dir.join(format!(".{name}.tmp-{}", Uuid::new_v4().simple()));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, dir.join(name))?;
        std::fs::File::open(dir)?.sync_all()
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot write {name}: {e}"));
    }
    Ok(())
}
