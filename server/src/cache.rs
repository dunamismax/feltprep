//! Memory-bounded LRU cache of loaded [`SolutionView`] instances.
//!
//! Keeps hot solutions warm in RAM so node, combo, EV, equity, EQR, blocker, and runout
//! queries answer in a few milliseconds without re-reading `.fpsol` archives or rebuilding
//! game trees. Evicts the least-recently-used views automatically whenever inserting a new
//! view would exceed `budget_bytes`, and deduplicates concurrent cold loads for the same
//! solution ID.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use engine::binary::DEFAULT_MAX_UNCOMPRESSED_BYTES;
use engine::query::SolutionView;
use engine::solution::Solution;
use serde::Serialize;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

/// Live cache telemetry (no personal data).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct CacheStats {
    pub entries: usize,
    pub used_bytes: usize,
    pub budget_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
}

struct Entry {
    view: Arc<SolutionView>,
    bytes: usize,
    last_used: u64,
}

#[derive(Default)]
struct State {
    entries: HashMap<Uuid, Entry>,
    used_bytes: usize,
    seq: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
    loading: HashMap<Uuid, Arc<Notify>>,
}

struct Inner {
    data_dir: PathBuf,
    budget_bytes: usize,
    max_uncompressed_bytes: usize,
    state: Mutex<State>,
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ensures an in-flight loading slot is always cleared and waiters woken, even on error
/// or task cancellation.
struct LoadingGuard {
    inner: Arc<Inner>,
    id: Uuid,
    notify: Arc<Notify>,
}

impl Drop for LoadingGuard {
    fn drop(&mut self) {
        {
            let mut s = lock(&self.inner.state);
            s.loading.remove(&self.id);
        }
        self.notify.notify_waiters();
    }
}

#[derive(Clone)]
pub struct SolutionCache(Arc<Inner>);

impl SolutionCache {
    pub fn new(data_dir: PathBuf, budget_bytes: usize) -> SolutionCache {
        SolutionCache(Arc::new(Inner {
            data_dir,
            budget_bytes,
            max_uncompressed_bytes: DEFAULT_MAX_UNCOMPRESSED_BYTES,
            state: Mutex::new(State::default()),
        }))
    }

    pub fn stats(&self) -> CacheStats {
        let s = lock(&self.0.state);
        CacheStats {
            entries: s.entries.len(),
            used_bytes: s.used_bytes,
            budget_bytes: self.0.budget_bytes,
            hits: s.hits,
            misses: s.misses,
            evictions: s.evictions,
        }
    }

    /// Returns a warm cached view without loading from disk, refreshing its recency.
    pub fn get_if_warm(&self, id: Uuid) -> Option<Arc<SolutionView>> {
        let mut s = lock(&self.0.state);
        let next_seq = s.seq.wrapping_add(1);
        let view = {
            let entry = s.entries.get_mut(&id)?;
            entry.last_used = next_seq;
            entry.view.clone()
        };
        s.seq = next_seq;
        s.hits += 1;
        Some(view)
    }

    /// Inserts `view` into the cache if it fits within `budget_bytes`, evicting
    /// least-recently-used entries until `used_bytes + bytes <= budget_bytes`.
    ///
    /// A single view larger than the entire cache budget is not retained so memory stays
    /// strictly bounded; the caller still receives its `Arc<SolutionView>`.
    pub fn put(&self, id: Uuid, view: Arc<SolutionView>) {
        let bytes = view.estimated_memory_bytes();
        let mut s = lock(&self.0.state);
        if let Some(old) = s.entries.remove(&id) {
            s.used_bytes = s.used_bytes.saturating_sub(old.bytes);
        }
        if bytes > self.0.budget_bytes {
            return;
        }
        while s.used_bytes + bytes > self.0.budget_bytes {
            let Some((&victim, _)) = s.entries.iter().min_by_key(|(_, e)| e.last_used) else {
                break;
            };
            if let Some(removed) = s.entries.remove(&victim) {
                s.used_bytes = s.used_bytes.saturating_sub(removed.bytes);
                s.evictions += 1;
            }
        }
        s.seq = s.seq.wrapping_add(1);
        let seq = s.seq;
        s.entries.insert(id, Entry { view, bytes, last_used: seq });
        s.used_bytes += bytes;
    }

    /// Removes `id` from the cache (called when a solution is deleted).
    pub fn invalidate(&self, id: Uuid) {
        let mut s = lock(&self.0.state);
        if let Some(removed) = s.entries.remove(&id) {
            s.used_bytes = s.used_bytes.saturating_sub(removed.bytes);
        }
    }

    /// Returns a warm `SolutionView` from RAM, or loads `solutions/{id}.fpsol` off the
    /// async runtime, validates its structure guard, caches it, and returns it.
    pub async fn get_or_load(&self, id: Uuid) -> ApiResult<Arc<SolutionView>> {
        loop {
            let waiter = {
                let mut s = lock(&self.0.state);
                let next_seq = s.seq.wrapping_add(1);
                if let Some(view) = s.entries.get_mut(&id).map(|entry| {
                    entry.last_used = next_seq;
                    entry.view.clone()
                }) {
                    s.seq = next_seq;
                    s.hits += 1;
                    return Ok(view);
                }
                if let Some(notify) = s.loading.get(&id).cloned() {
                    Some(notify)
                } else {
                    let notify = Arc::new(Notify::new());
                    s.loading.insert(id, notify.clone());
                    s.misses += 1;
                    None
                }
            };

            if let Some(notify) = waiter {
                notify.notified().await;
                continue;
            }

            let notify = {
                let s = lock(&self.0.state);
                s.loading.get(&id).cloned().unwrap_or_else(|| Arc::new(Notify::new()))
            };
            let _guard = LoadingGuard { inner: self.0.clone(), id, notify };

            let path = self.0.data_dir.join("solutions").join(format!("{id}.fpsol"));
            let max_uncompressed = self.0.max_uncompressed_bytes;
            let loaded = tokio::task::spawn_blocking(move || -> Result<SolutionView, LoadError> {
                let bytes = match std::fs::read(&path) {
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::NotFound),
                    Err(e) => return Err(LoadError::Corrupt(format!("cannot read archive: {e}"))),
                };
                let sol =
                    Solution::from_fpsol_bytes_with_limit(&bytes, max_uncompressed).map_err(LoadError::Corrupt)?;
                SolutionView::new(sol).map_err(LoadError::Corrupt)
            })
            .await
            .map_err(|e| ApiError::internal("load solution task", e))?;

            return match loaded {
                Ok(view) => {
                    let arc = Arc::new(view);
                    self.put(id, arc.clone());
                    Ok(arc)
                }
                Err(LoadError::NotFound) => Err(ApiError::not_found("solution")),
                Err(LoadError::Corrupt(e)) => Err(ApiError::internal("load solution archive", e)),
            };
        }
    }
}

enum LoadError {
    NotFound,
    Corrupt(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cfr::{DcfrParams, Solver};
    use engine::config::{Sizings, SolveConfig};
    use engine::nlhe::NlheGame;

    fn sample_view() -> Arc<SolutionView> {
        let mut cfg = SolveConfig {
            board: "Ks 7d 2c 8h 3d".into(),
            oop_range: "KK,A4s".into(),
            ip_range: "TT,JJ".into(),
            effective_stack: 10.0,
            starting_pot: 10.0,
            raise_cap: 0,
            ..SolveConfig::default()
        };
        cfg.sizings.oop.river.bet = Sizings::new(&[100.0], false);
        cfg.sizings.ip.river.bet = Sizings::new(&[100.0], false);
        let mut solver = Solver::new(NlheGame::new(&cfg).unwrap());
        solver.run(10, &DcfrParams::default(), 0, |_, _, _| {});
        Arc::new(SolutionView::new(Solution::from_solver(&solver, 0.01)).unwrap())
    }

    #[test]
    fn lru_evicts_least_recently_used_entry_when_budget_is_tight() {
        let dir = tempfile::tempdir().unwrap();
        let v1 = sample_view();
        let one = v1.estimated_memory_bytes();
        // Room for two views, not three.
        let cache = SolutionCache::new(dir.path().to_path_buf(), one * 2 + 1024);

        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        cache.put(a, v1.clone());
        cache.put(b, sample_view());
        assert_eq!(cache.stats().entries, 2);

        // Touch A so B becomes the least-recently-used entry.
        assert!(cache.get_if_warm(a).is_some());
        assert_eq!(cache.stats().hits, 1);

        cache.put(c, sample_view());
        assert_eq!(cache.stats().entries, 2);
        assert_eq!(cache.stats().evictions, 1);
        assert!(cache.get_if_warm(a).is_some(), "A was touched and stays warm");
        assert!(cache.get_if_warm(c).is_some(), "C was just inserted");
        assert!(cache.get_if_warm(b).is_none(), "B was least recently used and evicted");

        cache.invalidate(a);
        assert_eq!(cache.stats().entries, 1);
        assert!(cache.stats().used_bytes <= one);
    }

    #[test]
    fn oversized_entry_is_not_retained_beyond_budget() {
        let dir = tempfile::tempdir().unwrap();
        let v = sample_view();
        let cache = SolutionCache::new(dir.path().to_path_buf(), 1024);
        let id = Uuid::new_v4();
        cache.put(id, v);
        assert_eq!(cache.stats().entries, 0);
        assert_eq!(cache.stats().used_bytes, 0);
    }
}
