//! Privacy-preserving aggregate operational counts (`P6.2`).
//!
//! Exposes strictly aggregate operational totals (solution counts, disk bytes, solve job
//! outcomes, mean solve duration, aggregate report counts, and in-memory LRU cache hit
//! rate). Never reads or emits user emails, user IDs, IP addresses, titles, or personal
//! data.
//!
//! Exposed in two ways:
//! 1. Read-only Unix domain socket in systemd's `RuntimeDirectory` (`/run/feltprep-api/admin.sock`)
//!    while `feltprep-api serve` is running (skipped in `FELTPREP_CANDIDATE=1` mode).
//! 2. `feltprep-api --counts` (or `feltprep-api counts`), which reads the live admin socket
//!    when present or falls back to a read-only PostgreSQL aggregate query.

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::cache::CacheStats;
#[cfg(unix)]
use crate::state::AppState;

/// Default path for the read-only operational Unix socket inside systemd's RuntimeDirectory.
pub const DEFAULT_ADMIN_SOCKET: &str = "/run/feltprep-api/admin.sock";

/// Strictly aggregate operational snapshot (zero PII).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AggregateCounts {
    pub solutions_total: u64,
    pub solutions_featured: u64,
    pub solutions_private: u64,
    pub solution_disk_bytes: u64,
    pub checkpoint_disk_bytes: u64,
    pub solves_completed: u64,
    pub solves_cancelled: u64,
    pub solves_failed: u64,
    pub solves_running: u64,
    pub solves_queued: u64,
    pub avg_solve_ms: Option<f64>,
    pub reports_total: u64,
    pub reports_completed: u64,
    pub reports_active: u64,
    pub cache_entries: Option<usize>,
    pub cache_used_bytes: Option<usize>,
    pub cache_budget_bytes: Option<usize>,
    pub cache_hits: Option<u64>,
    pub cache_misses: Option<u64>,
    pub cache_evictions: Option<u64>,
    pub cache_hit_rate: Option<f64>,
    pub uptime_seconds: Option<u64>,
}

/// Computes the hit rate in `[0.0, 1.0]` when at least one cache lookup has occurred.
pub fn cache_hit_rate(hits: u64, misses: u64) -> Option<f64> {
    let total = hits.saturating_add(misses);
    if total == 0 {
        None
    } else {
        Some(hits as f64 / total as f64)
    }
}

/// Collects privacy-preserving aggregate counts from PostgreSQL and optional live cache telemetry.
pub async fn collect(
    db: &PgPool,
    cache: Option<CacheStats>,
    uptime_seconds: Option<u64>,
) -> Result<AggregateCounts, sqlx::Error> {
    let (solutions_total, solutions_featured, solutions_private, solution_disk_bytes, checkpoint_disk_bytes): (
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT count(*)::bigint, \
                count(*) FILTER (WHERE is_featured)::bigint, \
                count(*) FILTER (WHERE NOT is_featured)::bigint, \
                COALESCE(SUM(file_bytes), 0)::bigint, \
                COALESCE(SUM(checkpoint_bytes), 0)::bigint \
         FROM solutions",
    )
    .fetch_one(db)
    .await?;

    let (solves_completed, solves_cancelled, solves_failed, solves_running, solves_queued, avg_solve_ms): (
        i64,
        i64,
        i64,
        i64,
        i64,
        Option<f64>,
    ) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'completed')::bigint, \
                count(*) FILTER (WHERE status = 'cancelled')::bigint, \
                count(*) FILTER (WHERE status = 'failed')::bigint, \
                count(*) FILTER (WHERE status = 'running')::bigint, \
                count(*) FILTER (WHERE status = 'queued')::bigint, \
                AVG(EXTRACT(EPOCH FROM (finished_at - started_at)) * 1000.0) \
                    FILTER (WHERE status = 'completed' AND started_at IS NOT NULL AND finished_at IS NOT NULL)::double precision \
         FROM solve_jobs",
    )
    .fetch_one(db)
    .await?;

    let (reports_total, reports_completed, reports_active): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint, \
                count(*) FILTER (WHERE status = 'completed')::bigint, \
                count(*) FILTER (WHERE status IN ('queued', 'running'))::bigint \
         FROM reports",
    )
    .fetch_one(db)
    .await?;

    Ok(AggregateCounts {
        solutions_total: solutions_total.max(0) as u64,
        solutions_featured: solutions_featured.max(0) as u64,
        solutions_private: solutions_private.max(0) as u64,
        solution_disk_bytes: solution_disk_bytes.max(0) as u64,
        checkpoint_disk_bytes: checkpoint_disk_bytes.max(0) as u64,
        solves_completed: solves_completed.max(0) as u64,
        solves_cancelled: solves_cancelled.max(0) as u64,
        solves_failed: solves_failed.max(0) as u64,
        solves_running: solves_running.max(0) as u64,
        solves_queued: solves_queued.max(0) as u64,
        avg_solve_ms: avg_solve_ms.filter(|v| v.is_finite() && *v >= 0.0),
        reports_total: reports_total.max(0) as u64,
        reports_completed: reports_completed.max(0) as u64,
        reports_active: reports_active.max(0) as u64,
        cache_entries: cache.map(|c| c.entries),
        cache_used_bytes: cache.map(|c| c.used_bytes),
        cache_budget_bytes: cache.map(|c| c.budget_bytes),
        cache_hits: cache.map(|c| c.hits),
        cache_misses: cache.map(|c| c.misses),
        cache_evictions: cache.map(|c| c.evictions),
        cache_hit_rate: cache.and_then(|c| cache_hit_rate(c.hits, c.misses)),
        uptime_seconds,
    })
}

/// Formats an [`AggregateCounts`] snapshot into compact, privacy-safe log lines.
pub fn format_summary(c: &AggregateCounts) -> String {
    let avg = match c.avg_solve_ms {
        Some(ms) if ms >= 1000.0 => format!("{:.2}s", ms / 1000.0),
        Some(ms) => format!("{ms:.0}ms"),
        None => "n/a".to_string(),
    };
    let sol_mb = c.solution_disk_bytes as f64 / (1024.0 * 1024.0);
    let ckpt_mb = c.checkpoint_disk_bytes as f64 / (1024.0 * 1024.0);
    let cache_line = match (c.cache_entries, c.cache_used_bytes, c.cache_budget_bytes, c.cache_hits, c.cache_misses) {
        (Some(entries), Some(used), Some(budget), Some(hits), Some(misses)) => {
            let pct = match c.cache_hit_rate {
                Some(r) => format!("{:.1}%", r * 100.0),
                None => "n/a".to_string(),
            };
            format!(
                "cache: entries={entries} used={:.1}MiB/{:.0}MiB hits={hits} misses={misses} hit_rate={pct} evictions={}",
                used as f64 / (1024.0 * 1024.0),
                budget as f64 / (1024.0 * 1024.0),
                c.cache_evictions.unwrap_or(0),
            )
        }
        _ => "cache: unavailable (offline DB query)".to_string(),
    };
    let uptime = c.uptime_seconds.map(|u| format!(" uptime={u}s")).unwrap_or_default();
    format!(
        "solutions: total={} (featured={} private={}) disk={:.2}MiB checkpoints={:.2}MiB\n\
         solves: completed={} cancelled={} failed={} running={} queued={} avg_time={}\n\
         reports: total={} completed={} active={}\n\
         {}{}",
        c.solutions_total,
        c.solutions_featured,
        c.solutions_private,
        sol_mb,
        ckpt_mb,
        c.solves_completed,
        c.solves_cancelled,
        c.solves_failed,
        c.solves_running,
        c.solves_queued,
        avg,
        c.reports_total,
        c.reports_completed,
        c.reports_active,
        cache_line,
        uptime,
    )
}

/// Binds a read-only Unix domain socket that serves JSON [`AggregateCounts`] snapshots
/// until the server's shutdown signal fires.
#[cfg(unix)]
pub fn spawn_admin_socket(path: PathBuf, state: AppState) -> Result<tokio::task::JoinHandle<()>, String> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixListener;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("admin socket dir {}: {e}", parent.display()))?;
        }
    }
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("remove stale admin socket {}: {e}", path.display()))?;
    }
    let listener = UnixListener::bind(&path).map_err(|e| format!("bind admin socket {}: {e}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o660))
        .map_err(|e| format!("chmod admin socket {}: {e}", path.display()))?;
    tracing::info!(socket = %path.display(), "read-only admin counts socket ready");

    let mut shutdown = state.shutdown_signal();
    let handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                accept = listener.accept() => {
                    let Ok((mut stream, _)) = accept else { break };
                    let st = state.clone();
                    tokio::spawn(async move {
                        let res = tokio::time::timeout(
                            Duration::from_secs(5),
                            collect(st.db(), Some(st.cache().stats()), Some(st.uptime_secs())),
                        ).await;
                        if let Ok(Ok(counts)) = res {
                            if let Ok(mut bytes) = serde_json::to_vec(&counts) {
                                bytes.push(b'\n');
                                let _ = stream.write_all(&bytes).await;
                            }
                        }
                        let _ = stream.shutdown().await;
                    });
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    });
    Ok(handle)
}

/// Connects to a live read-only admin socket and decodes its [`AggregateCounts`] payload.
#[cfg(unix)]
pub async fn read_admin_socket(path: &Path) -> Result<AggregateCounts, String> {
    use tokio::io::AsyncReadExt;
    use tokio::net::UnixStream;

    let mut stream = tokio::time::timeout(Duration::from_secs(3), UnixStream::connect(path))
        .await
        .map_err(|_| format!("timed out connecting to {}", path.display()))?
        .map_err(|e| format!("cannot connect to {}: {e}", path.display()))?;
    let mut buf = Vec::with_capacity(1024);
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut buf))
        .await
        .map_err(|_| format!("timed out reading from {}", path.display()))?
        .map_err(|e| format!("read error on {}: {e}", path.display()))?;
    serde_json::from_slice(&buf).map_err(|e| format!("invalid counts payload from {}: {e}", path.display()))
}

#[cfg(not(unix))]
pub async fn read_admin_socket(_path: &Path) -> Result<AggregateCounts, String> {
    Err("admin unix socket is not supported on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hit_rate_handles_zero_and_normal_counts() {
        assert_eq!(cache_hit_rate(0, 0), None);
        assert_eq!(cache_hit_rate(3, 1), Some(0.75));
        assert_eq!(cache_hit_rate(0, 5), Some(0.0));
        assert_eq!(cache_hit_rate(10, 0), Some(1.0));
    }

    #[test]
    fn summary_format_contains_key_operational_metrics_and_no_pii() {
        let counts = AggregateCounts {
            solutions_total: 12,
            solutions_featured: 3,
            solutions_private: 9,
            solution_disk_bytes: 15 * 1024 * 1024,
            checkpoint_disk_bytes: 4 * 1024 * 1024,
            solves_completed: 10,
            solves_cancelled: 2,
            solves_failed: 1,
            solves_running: 0,
            solves_queued: 0,
            avg_solve_ms: Some(1450.0),
            reports_total: 2,
            reports_completed: 1,
            reports_active: 1,
            cache_entries: Some(3),
            cache_used_bytes: Some(20 * 1024 * 1024),
            cache_budget_bytes: Some(512 * 1024 * 1024),
            cache_hits: Some(90),
            cache_misses: Some(10),
            cache_evictions: Some(0),
            cache_hit_rate: Some(0.9),
            uptime_seconds: Some(3600),
        };
        let text = format_summary(&counts);
        assert!(text.contains("solutions: total=12 (featured=3 private=9)"));
        assert!(text.contains("solves: completed=10 cancelled=2 failed=1"));
        assert!(text.contains("avg_time=1.45s"));
        assert!(text.contains("hit_rate=90.0%"));
        assert!(text.contains("uptime=3600s"));
    }
}
