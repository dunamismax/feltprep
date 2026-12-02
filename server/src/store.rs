//! Solution library persistence, per-user storage quotas, checkpoint retention, and
//! idempotent seeding of bundled featured examples.
//!
//! `.fpsol` archives live under `FELTPREP_DATA_DIR/solutions/<uuid>.fpsol` and warm-start
//! `.fpckpt` checkpoints under `FELTPREP_DATA_DIR/checkpoints/<uuid>.fpckpt`. Filesystem
//! paths always come from validated database UUIDs, never from client input.

use std::path::Path;

use chrono::{DateTime, Utc};
use engine::cards;
use engine::solution::Solution;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Viewer;
use crate::cache::SolutionCache;
use crate::error::{ApiError, ApiResult};
use crate::jobs::{street_name, write_atomic, Storage};

/// Maximum lengths for user-editable solution metadata.
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_NOTES_CHARS: usize = 10_000;
pub const MAX_TAGS: usize = 20;
pub const MAX_TAG_CHARS: usize = 40;

/// Stable UUIDs for the bundled curated examples (`solutions/examples/*.fpsol`).
pub const FEATURED_TURN_SRP_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0001);
pub const FEATURED_RIVER_SRP_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0002);
pub const FEATURED_FLOP_SRP_ID: Uuid = Uuid::from_u128(0x0190_0000_0000_7000_8000_0000_0000_0003);

pub struct FeaturedExampleSpec {
    pub id: Uuid,
    pub slug: &'static str,
    pub filename: &'static str,
    pub title: &'static str,
    pub notes: &'static str,
    pub tags: &'static [&'static str],
    pub storage_mode: Storage,
}

/// Curated pre-solved examples bundled with FeltPrep and seeded idempotently on boot.
pub const FEATURED_EXAMPLES: &[FeaturedExampleSpec] = &[
    FeaturedExampleSpec {
        id: FEATURED_TURN_SRP_ID,
        slug: "turn-srp-qjh2h8c",
        filename: "turn-srp-qjh2h8c.fpsol",
        title: "BTN vs BB · Turn SRP (Qs Jh 2h 8c)",
        notes: "Curated 100bb single-raised pot starting on the turn (Qs Jh 2h 8c, pot 5.5, stack 97.5). \
                Solved in f32 to under 0.10% pot measured exploitability.",
        tags: &["featured", "turn", "srp", "100bb", "btn-vs-bb"],
        storage_mode: Storage::F32,
    },
    FeaturedExampleSpec {
        id: FEATURED_RIVER_SRP_ID,
        slug: "river-srp-qjh2h8c4d",
        filename: "river-srp-qjh2h8c4d.fpsol",
        title: "BTN vs BB · River SRP (Qs Jh 2h 8c 4d)",
        notes: "Curated 100bb single-raised river spot (Qs Jh 2h 8c 4d, pot 14.0, stack 88.0) with 33%/75%/all-in \
                sizings. Solved in f32 to under 0.10% pot measured exploitability.",
        tags: &["featured", "river", "srp", "100bb", "btn-vs-bb"],
        storage_mode: Storage::F32,
    },
    FeaturedExampleSpec {
        id: FEATURED_FLOP_SRP_ID,
        slug: "flop-srp-qjh2h",
        filename: "flop-srp-qjh2h.fpsol",
        title: "Flop Study · Qs Jh 2h (i16 · 1,226 runouts)",
        notes: "Curated full-tree flop spot (Qs Jh 2h, pot 6.0, stack 40.0, all 49 turn × 48 river runouts). \
                Solved in i16 quantized storage to 0.21% pot measured exploitability.",
        tags: &["featured", "flop", "i16", "multi-street"],
        storage_mode: Storage::I16,
    },
];

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct SolutionRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub slug: Option<String>,
    pub title: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub street: String,
    pub board: String,
    pub pot: f64,
    pub effective_stack: f64,
    pub payoff_unit: String,
    pub iterations: i64,
    pub exploitability_chips: f32,
    pub exploitability_pct: f32,
    pub root_ev_oop: f32,
    pub root_ev_ip: f32,
    pub node_count: i32,
    pub has_locks: bool,
    pub storage_mode: String,
    pub file_bytes: i64,
    pub checkpoint_bytes: i64,
    pub parent_solution_id: Option<Uuid>,
    pub is_featured: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// `SELECT <every SolutionRow column> FROM solutions <tail>` as one literal string
/// (sqlx 0.9 accepts only literal SQL).
macro_rules! select_solutions {
    ($tail:literal) => {
        concat!(
            "SELECT id, user_id, slug, title, notes, tags, street, board, pot, effective_stack, \
             payoff_unit, iterations, exploitability_chips, exploitability_pct, root_ev_oop, root_ev_ip, \
             node_count, has_locks, storage_mode, file_bytes, checkpoint_bytes, parent_solution_id, \
             is_featured, created_at, updated_at FROM solutions ",
            $tail
        )
    };
}

/// Library listing & metadata summary returned by `/api/v1/solutions*`.
#[derive(Clone, Debug, Serialize)]
pub struct SolutionSummary {
    pub id: Uuid,
    pub slug: Option<String>,
    pub title: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub street: String,
    pub board: String,
    pub pot: f64,
    pub effective_stack: f64,
    pub payoff_unit: String,
    pub metric: &'static str,
    pub iterations: u64,
    pub exploitability_chips: f32,
    pub exploitability_pct: f32,
    pub root_evs: [f32; 2],
    pub node_count: u32,
    pub has_locks: bool,
    pub storage_mode: String,
    pub file_bytes: u64,
    pub checkpoint_bytes: u64,
    pub has_checkpoint: bool,
    pub parent_solution_id: Option<Uuid>,
    pub is_featured: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<SolutionRow> for SolutionSummary {
    fn from(r: SolutionRow) -> SolutionSummary {
        let metric = if r.payoff_unit == "cste" { "nashconv" } else { "exploitability" };
        let ckpt = r.checkpoint_bytes.max(0) as u64;
        SolutionSummary {
            id: r.id,
            slug: r.slug,
            title: r.title,
            notes: r.notes,
            tags: r.tags,
            street: r.street,
            board: r.board,
            pot: r.pot,
            effective_stack: r.effective_stack,
            payoff_unit: r.payoff_unit,
            metric,
            iterations: r.iterations.max(0) as u64,
            exploitability_chips: r.exploitability_chips,
            exploitability_pct: r.exploitability_pct,
            root_evs: [r.root_ev_oop, r.root_ev_ip],
            node_count: r.node_count.max(0) as u32,
            has_locks: r.has_locks,
            storage_mode: r.storage_mode,
            file_bytes: r.file_bytes.max(0) as u64,
            checkpoint_bytes: ckpt,
            has_checkpoint: ckpt > 0,
            parent_solution_id: r.parent_solution_id,
            is_featured: r.is_featured,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// Filter parameters for `GET /api/v1/solutions`.
#[derive(Clone, Debug)]
pub struct ListFilter {
    pub street: Option<String>,
    pub board: Option<String>,
    pub tag: Option<String>,
    pub q: Option<String>,
    pub payoff_unit: Option<String>,
    pub featured: Option<bool>,
    pub limit: i64,
    pub offset: i64,
}

/// Per-user storage breakdown (immutable `.fpsol` files plus prunable `.fpckpt` files).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct StorageUsage {
    pub solution_bytes: u64,
    pub checkpoint_bytes: u64,
    pub total_bytes: u64,
    pub quota_bytes: u64,
    pub unlimited: bool,
}

/// Default human-friendly title for a newly solved or imported spot.
pub fn default_title(street: &str, board: &str, is_resume: bool) -> String {
    default_title_with_flags(street, board, is_resume, false)
}

pub fn default_title_with_flags(street: &str, board: &str, is_resume: bool, has_locks: bool) -> String {
    let label = match street {
        "flop" => "Flop",
        "turn" => "Turn",
        "river" => "River",
        _ => "Spot",
    };
    if is_resume {
        format!("{label} · {board} (deeper)")
    } else if has_locks {
        format!("{label} · {board} (locked)")
    } else {
        format!("{label} · {board}")
    }
}

pub fn validate_title(raw: &str) -> ApiResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_config("title must not be empty"));
    }
    if trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::invalid_config(format!("title is limited to {MAX_TITLE_CHARS} characters")));
    }
    Ok(trimmed.to_string())
}

pub fn validate_notes(raw: &str) -> ApiResult<String> {
    if raw.chars().count() > MAX_NOTES_CHARS {
        return Err(ApiError::invalid_config(format!("notes are limited to {MAX_NOTES_CHARS} characters")));
    }
    Ok(raw.to_string())
}

pub fn normalize_tags(raw: &[String]) -> ApiResult<Vec<String>> {
    let mut out = Vec::with_capacity(raw.len());
    for tag in raw {
        let t = tag.trim().to_ascii_lowercase();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_TAG_CHARS {
            return Err(ApiError::invalid_config(format!("each tag is limited to {MAX_TAG_CHARS} characters")));
        }
        if !out.contains(&t) {
            out.push(t);
        }
        if out.len() > MAX_TAGS {
            return Err(ApiError::invalid_config(format!("at most {MAX_TAGS} tags per solution")));
        }
    }
    Ok(out)
}

fn is_valid_slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Lists solutions visible to `viewer` with pagination and filters.
pub async fn list_solutions(db: &PgPool, viewer: Viewer, f: &ListFilter) -> ApiResult<(Vec<SolutionSummary>, u64)> {
    let total: (i64,) = sqlx::query_as(
        "SELECT count(*) FROM solutions \
         WHERE (($1::boolean AND (is_featured OR user_id IS NULL)) \
                OR (NOT $1::boolean AND (is_featured OR ($2::uuid IS NOT NULL AND user_id = $2::uuid)))) \
           AND ($3::boolean IS NULL OR is_featured = $3::boolean) \
           AND ($4::text IS NULL OR street = $4::text) \
           AND ($5::text IS NULL OR strpos(lower(board), lower($5::text)) > 0) \
           AND ($6::text IS NULL OR $6::text = ANY(tags)) \
           AND ($7::text IS NULL OR payoff_unit = $7::text) \
           AND ($8::text IS NULL \
                OR strpos(lower(title), lower($8::text)) > 0 \
                OR strpos(lower(board), lower($8::text)) > 0 \
                OR strpos(lower(notes), lower($8::text)) > 0 \
                OR EXISTS (SELECT 1 FROM unnest(tags) AS t WHERE strpos(lower(t), lower($8::text)) > 0))",
    )
    .bind(viewer.can_read_unowned)
    .bind(viewer.user_id)
    .bind(f.featured)
    .bind(f.street.as_deref())
    .bind(f.board.as_deref())
    .bind(f.tag.as_deref())
    .bind(f.payoff_unit.as_deref())
    .bind(f.q.as_deref())
    .fetch_one(db)
    .await
    .map_err(ApiError::db)?;

    let rows = sqlx::query_as::<_, SolutionRow>(select_solutions!(
        "WHERE (($1::boolean AND (is_featured OR user_id IS NULL)) \
                OR (NOT $1::boolean AND (is_featured OR ($2::uuid IS NOT NULL AND user_id = $2::uuid)))) \
           AND ($3::boolean IS NULL OR is_featured = $3::boolean) \
           AND ($4::text IS NULL OR street = $4::text) \
           AND ($5::text IS NULL OR strpos(lower(board), lower($5::text)) > 0) \
           AND ($6::text IS NULL OR $6::text = ANY(tags)) \
           AND ($7::text IS NULL OR payoff_unit = $7::text) \
           AND ($8::text IS NULL \
                OR strpos(lower(title), lower($8::text)) > 0 \
                OR strpos(lower(board), lower($8::text)) > 0 \
                OR strpos(lower(notes), lower($8::text)) > 0 \
                OR EXISTS (SELECT 1 FROM unnest(tags) AS t WHERE strpos(lower(t), lower($8::text)) > 0)) \
         ORDER BY is_featured DESC, created_at DESC, id DESC \
         LIMIT $9 OFFSET $10"
    ))
    .bind(viewer.can_read_unowned)
    .bind(viewer.user_id)
    .bind(f.featured)
    .bind(f.street.as_deref())
    .bind(f.board.as_deref())
    .bind(f.tag.as_deref())
    .bind(f.payoff_unit.as_deref())
    .bind(f.q.as_deref())
    .bind(f.limit)
    .bind(f.offset)
    .fetch_all(db)
    .await
    .map_err(ApiError::db)?;

    Ok((rows.into_iter().map(SolutionSummary::from).collect(), total.0.max(0) as u64))
}

/// Returns all bundled featured examples in stable canonical order (Turn default, River, Flop).
pub async fn list_featured(db: &PgPool) -> ApiResult<Vec<SolutionSummary>> {
    let rows = sqlx::query_as::<_, SolutionRow>(select_solutions!("WHERE is_featured = true ORDER BY id ASC"))
        .fetch_all(db)
        .await
        .map_err(ApiError::db)?;
    Ok(rows.into_iter().map(SolutionSummary::from).collect())
}

/// Resolves a solution by UUID or slug, enforcing read access (`404` when inaccessible so
/// private IDs never leak across accounts).
pub async fn get_accessible(db: &PgPool, id_or_slug: &str, viewer: Viewer) -> ApiResult<SolutionRow> {
    let row = if let Ok(id) = Uuid::parse_str(id_or_slug) {
        sqlx::query_as::<_, SolutionRow>(select_solutions!("WHERE id = $1"))
            .bind(id)
            .fetch_optional(db)
            .await
            .map_err(ApiError::db)?
    } else if is_valid_slug(id_or_slug) {
        sqlx::query_as::<_, SolutionRow>(select_solutions!("WHERE slug = $1"))
            .bind(id_or_slug)
            .fetch_optional(db)
            .await
            .map_err(ApiError::db)?
    } else {
        return Err(ApiError::not_found("solution"));
    };

    let Some(row) = row else {
        return Err(ApiError::not_found("solution"));
    };
    if !viewer.can_access_solution(row.is_featured, row.user_id) {
        return Err(ApiError::not_found("solution"));
    }
    Ok(row)
}

/// Loads a solution for mutation (`PATCH` / `DELETE`), refusing featured examples with
/// `403 featured_read_only` and foreign private rows with `404 not_found`.
pub async fn get_owned_for_mutation(db: &PgPool, id: Uuid, owner: Option<Uuid>) -> ApiResult<SolutionRow> {
    let Some(row) = sqlx::query_as::<_, SolutionRow>(select_solutions!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(ApiError::db)?
    else {
        return Err(ApiError::not_found("solution"));
    };
    if row.is_featured {
        return Err(ApiError::featured_read_only());
    }
    if row.user_id != owner {
        return Err(ApiError::not_found("solution"));
    }
    Ok(row)
}

/// Updates title, notes, and/or tags on an owned private solution.
pub async fn update_metadata(
    db: &PgPool,
    id: Uuid,
    owner: Option<Uuid>,
    title: Option<String>,
    notes: Option<String>,
    tags: Option<Vec<String>>,
) -> ApiResult<SolutionSummary> {
    let existing = get_owned_for_mutation(db, id, owner).await?;
    let next_title = match title {
        Some(t) => validate_title(&t)?,
        None => existing.title,
    };
    let next_notes = match notes {
        Some(n) => validate_notes(&n)?,
        None => existing.notes,
    };
    let next_tags = match tags {
        Some(t) => normalize_tags(&t)?,
        None => existing.tags,
    };
    let updated = sqlx::query_as::<_, SolutionRow>(
        "UPDATE solutions SET title = $2, notes = $3, tags = $4, updated_at = now() \
         WHERE id = $1 AND NOT is_featured AND user_id IS NOT DISTINCT FROM $5 \
         RETURNING id, user_id, slug, title, notes, tags, street, board, pot, effective_stack, \
                   payoff_unit, iterations, exploitability_chips, exploitability_pct, root_ev_oop, root_ev_ip, \
                   node_count, has_locks, storage_mode, file_bytes, checkpoint_bytes, parent_solution_id, \
                   is_featured, created_at, updated_at",
    )
    .bind(id)
    .bind(&next_title)
    .bind(&next_notes)
    .bind(&next_tags)
    .bind(owner)
    .fetch_optional(db)
    .await
    .map_err(ApiError::db)?
    .ok_or_else(|| ApiError::not_found("solution"))?;

    Ok(updated.into())
}

/// Deletes an owned private solution row, evicts it from the LRU cache, and removes its
/// `.fpsol` and `.fpckpt` files from disk.
pub async fn delete_solution(
    db: &PgPool,
    data_dir: &Path,
    cache: &SolutionCache,
    id: Uuid,
    owner: Option<Uuid>,
) -> ApiResult<()> {
    let _ = get_owned_for_mutation(db, id, owner).await?;
    let res =
        sqlx::query("DELETE FROM solutions WHERE id = $1 AND NOT is_featured AND user_id IS NOT DISTINCT FROM $2")
            .bind(id)
            .bind(owner)
            .execute(db)
            .await
            .map_err(ApiError::db)?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("solution"));
    }
    cache.invalidate(id);
    remove_if_exists(&data_dir.join("solutions").join(format!("{id}.fpsol"))).await;
    remove_if_exists(&data_dir.join("checkpoints").join(format!("{id}.fpckpt"))).await;
    Ok(())
}

/// Returns current `.fpsol` and `.fpckpt` disk usage for `owner` (excluding featured rows).
/// When `quota_bytes == u64::MAX` (hosted super-admin `owner`), reports `unlimited = true`
/// and `quota_bytes = 0`.
pub async fn user_storage_usage(db: &PgPool, owner: Option<Uuid>, quota_bytes: u64) -> ApiResult<StorageUsage> {
    let (sol_b, ckpt_b): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(file_bytes), 0)::bigint, COALESCE(SUM(checkpoint_bytes), 0)::bigint \
         FROM solutions WHERE NOT is_featured AND user_id IS NOT DISTINCT FROM $1",
    )
    .bind(owner)
    .fetch_one(db)
    .await
    .map_err(ApiError::db)?;
    let solution_bytes = sol_b.max(0) as u64;
    let checkpoint_bytes = ckpt_b.max(0) as u64;
    let unlimited = quota_bytes == u64::MAX;
    Ok(StorageUsage {
        solution_bytes,
        checkpoint_bytes,
        total_bytes: solution_bytes.saturating_add(checkpoint_bytes),
        quota_bytes: if unlimited { 0 } else { quota_bytes },
        unlimited,
    })
}

/// Fast quota pre-check before admitting a solve or import: prunes the user's oldest
/// checkpoints if needed, and rejects with `507 storage_quota_exceeded` if immutable
/// `.fpsol` storage plus `needed_bytes` still exceeds `quota_bytes`.
/// Hosted super admins pass `quota_bytes == u64::MAX` and bypass per-user quota caps.
pub async fn ensure_quota_room(
    db: &PgPool,
    data_dir: &Path,
    owner: Option<Uuid>,
    needed_bytes: u64,
    quota_bytes: u64,
) -> ApiResult<StorageUsage> {
    let usage = user_storage_usage(db, owner, quota_bytes).await?;
    if usage.unlimited || usage.total_bytes.saturating_add(needed_bytes) <= quota_bytes {
        return Ok(usage);
    }
    // Checkpoints are warm-start caches; prune oldest ones for this user to make room.
    let _ = prune_user_checkpoints_to_fit(db, data_dir, owner, needed_bytes, quota_bytes).await?;
    let usage = user_storage_usage(db, owner, quota_bytes).await?;
    if usage.total_bytes.saturating_add(needed_bytes) > quota_bytes {
        return Err(ApiError::storage_quota_exceeded(usage.total_bytes, needed_bytes, quota_bytes));
    }
    Ok(usage)
}

/// Prunes `owner`'s oldest `.fpckpt` checkpoints until `total_bytes + needed_bytes <= quota_bytes`.
pub async fn prune_user_checkpoints_to_fit(
    db: &PgPool,
    data_dir: &Path,
    owner: Option<Uuid>,
    needed_bytes: u64,
    quota_bytes: u64,
) -> ApiResult<u64> {
    let usage = user_storage_usage(db, owner, quota_bytes).await?;
    let mut current = usage.total_bytes;
    if current.saturating_add(needed_bytes) <= quota_bytes {
        return Ok(0);
    }
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, checkpoint_bytes FROM solutions \
         WHERE NOT is_featured AND user_id IS NOT DISTINCT FROM $1 AND checkpoint_bytes > 0 \
         ORDER BY COALESCE(checkpoint_accessed_at, created_at) ASC, created_at ASC",
    )
    .bind(owner)
    .fetch_all(db)
    .await
    .map_err(ApiError::db)?;

    let mut freed = 0u64;
    for (id, bytes) in rows {
        if current.saturating_add(needed_bytes) <= quota_bytes {
            break;
        }
        clear_checkpoint(db, data_dir, id).await?;
        let b = bytes.max(0) as u64;
        current = current.saturating_sub(b);
        freed = freed.saturating_add(b);
    }
    Ok(freed)
}

/// Enforces checkpoint TTL and global LRU disk cap across all solutions.
pub async fn prune_checkpoints_global(
    db: &PgPool,
    data_dir: &Path,
    ttl_secs: u64,
    max_disk_bytes: u64,
) -> ApiResult<u64> {
    let mut freed = 0u64;

    // 1. TTL expiry pass.
    if ttl_secs > 0 {
        let cutoff = Utc::now() - chrono::TimeDelta::seconds(ttl_secs.min(i64::MAX as u64) as i64);
        let expired: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT id, checkpoint_bytes FROM solutions \
             WHERE checkpoint_bytes > 0 AND COALESCE(checkpoint_accessed_at, created_at) < $1",
        )
        .bind(cutoff)
        .fetch_all(db)
        .await
        .map_err(ApiError::db)?;
        for (id, bytes) in expired {
            clear_checkpoint(db, data_dir, id).await?;
            freed = freed.saturating_add(bytes.max(0) as u64);
        }
    }

    // 2. Global LRU disk budget pass.
    let (total_i64,): (i64,) =
        sqlx::query_as("SELECT COALESCE(SUM(checkpoint_bytes), 0)::bigint FROM solutions WHERE checkpoint_bytes > 0")
            .fetch_one(db)
            .await
            .map_err(ApiError::db)?;
    let mut total = total_i64.max(0) as u64;
    if total > max_disk_bytes {
        let oldest: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT id, checkpoint_bytes FROM solutions \
             WHERE checkpoint_bytes > 0 \
             ORDER BY COALESCE(checkpoint_accessed_at, created_at) ASC, created_at ASC",
        )
        .fetch_all(db)
        .await
        .map_err(ApiError::db)?;
        for (id, bytes) in oldest {
            if total <= max_disk_bytes {
                break;
            }
            clear_checkpoint(db, data_dir, id).await?;
            let b = bytes.max(0) as u64;
            total = total.saturating_sub(b);
            freed = freed.saturating_add(b);
        }
    }

    Ok(freed)
}

async fn clear_checkpoint(db: &PgPool, data_dir: &Path, id: Uuid) -> ApiResult<()> {
    remove_if_exists(&data_dir.join("checkpoints").join(format!("{id}.fpckpt"))).await;
    sqlx::query("UPDATE solutions SET checkpoint_bytes = 0, checkpoint_accessed_at = NULL WHERE id = $1")
        .bind(id)
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    Ok(())
}

/// Refreshes LRU recency when a checkpoint is used by Solve Deeper.
pub async fn touch_checkpoint(db: &PgPool, id: Uuid) -> ApiResult<()> {
    sqlx::query("UPDATE solutions SET checkpoint_accessed_at = now() WHERE id = $1 AND checkpoint_bytes > 0")
        .bind(id)
        .execute(db)
        .await
        .map_err(ApiError::db)?;
    Ok(())
}

/// Parameters for inserting a newly solved or imported solution row.
pub struct NewSolutionRecord {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub title: String,
    pub notes: String,
    pub tags: Vec<String>,
    pub street: String,
    pub board: String,
    pub pot: f64,
    pub effective_stack: f64,
    pub payoff_unit: String,
    pub iterations: u64,
    pub exploitability_chips: f32,
    pub exploitability_pct: f32,
    pub root_evs: [f32; 2],
    pub node_count: u32,
    pub has_locks: bool,
    pub storage_mode: Storage,
    pub file_bytes: u64,
    pub checkpoint_bytes: u64,
    pub parent_solution_id: Option<Uuid>,
}

/// Inserts a private solution row into PostgreSQL, enforcing per-user storage quota.
///
/// If keeping `checkpoint_bytes` would breach the user's quota even after pruning older
/// checkpoints, the new checkpoint is dropped so the `.fpsol` solution itself still saves.
pub async fn register_solution(
    db: &PgPool,
    data_dir: &Path,
    mut rec: NewSolutionRecord,
    user_quota_bytes: u64,
    checkpoint_ttl_secs: u64,
    max_checkpoint_disk_bytes: u64,
) -> Result<SolutionSummary, String> {
    // 1. Ensure the `.fpsol` file itself fits (pruning old checkpoints first if needed).
    let _ = prune_user_checkpoints_to_fit(
        db,
        data_dir,
        rec.user_id,
        rec.file_bytes.saturating_add(rec.checkpoint_bytes),
        user_quota_bytes,
    )
    .await
    .map_err(|e| e.message)?;

    let usage = user_storage_usage(db, rec.user_id, user_quota_bytes).await.map_err(|e| e.message)?;
    if usage.total_bytes.saturating_add(rec.file_bytes) > user_quota_bytes {
        remove_if_exists(&data_dir.join("solutions").join(format!("{}.fpsol", rec.id))).await;
        remove_if_exists(&data_dir.join("checkpoints").join(format!("{}.fpckpt", rec.id))).await;
        return Err("storage quota exceeded; delete old solutions to free space".to_string());
    }

    // 2. If the new checkpoint pushes over the user's quota or global checkpoint cap, drop it.
    if rec.checkpoint_bytes > 0
        && (usage.total_bytes.saturating_add(rec.file_bytes).saturating_add(rec.checkpoint_bytes) > user_quota_bytes
            || rec.checkpoint_bytes > max_checkpoint_disk_bytes)
    {
        remove_if_exists(&data_dir.join("checkpoints").join(format!("{}.fpckpt", rec.id))).await;
        rec.checkpoint_bytes = 0;
    }

    let ckpt_at = (rec.checkpoint_bytes > 0).then(Utc::now);
    let row = sqlx::query_as::<_, SolutionRow>(
        "INSERT INTO solutions ( \
             id, user_id, title, notes, tags, street, board, pot, effective_stack, payoff_unit, \
             iterations, exploitability_chips, exploitability_pct, root_ev_oop, root_ev_ip, \
             node_count, has_locks, storage_mode, file_bytes, checkpoint_bytes, checkpoint_accessed_at, \
             parent_solution_id, is_featured \
         ) VALUES ( \
             $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, \
             $11, $12, $13, $14, $15, \
             $16, $17, $18, $19, $20, $21, \
             $22, false \
         ) \
         RETURNING id, user_id, slug, title, notes, tags, street, board, pot, effective_stack, \
                   payoff_unit, iterations, exploitability_chips, exploitability_pct, root_ev_oop, root_ev_ip, \
                   node_count, has_locks, storage_mode, file_bytes, checkpoint_bytes, parent_solution_id, \
                   is_featured, created_at, updated_at",
    )
    .bind(rec.id)
    .bind(rec.user_id)
    .bind(&rec.title)
    .bind(&rec.notes)
    .bind(&rec.tags)
    .bind(&rec.street)
    .bind(&rec.board)
    .bind(rec.pot)
    .bind(rec.effective_stack)
    .bind(&rec.payoff_unit)
    .bind(rec.iterations as i64)
    .bind(rec.exploitability_chips)
    .bind(rec.exploitability_pct)
    .bind(rec.root_evs[0])
    .bind(rec.root_evs[1])
    .bind(rec.node_count as i32)
    .bind(rec.has_locks)
    .bind(rec.storage_mode.as_str())
    .bind(rec.file_bytes as i64)
    .bind(rec.checkpoint_bytes as i64)
    .bind(ckpt_at)
    .bind(rec.parent_solution_id)
    .fetch_one(db)
    .await
    .map_err(|e| format!("database error recording solution ({})", crate::error::db_error_kind(&e)))?;

    if let Err(e) = prune_checkpoints_global(db, data_dir, checkpoint_ttl_secs, max_checkpoint_disk_bytes).await {
        tracing::warn!(error = %e.message, "checkpoint pruning failed after registering solution");
    }

    Ok(row.into())
}

/// Seeds bundled curated `.fpsol` examples idempotently into `data_dir/solutions/` and
/// PostgreSQL `solutions` with `is_featured = true`. Never called in candidate mode.
pub async fn seed_featured_examples(db: &PgPool, data_dir: &Path, examples_dir: &Path) -> Result<usize, String> {
    let mut seeded = 0usize;
    let solutions_dir = data_dir.join("solutions");
    std::fs::create_dir_all(&solutions_dir).map_err(|e| format!("cannot create solutions dir: {e}"))?;

    for spec in FEATURED_EXAMPLES {
        let src = examples_dir.join(spec.filename);
        if !src.is_file() {
            tracing::warn!(file = %src.display(), slug = spec.slug, "featured example file missing; skipping seed");
            continue;
        }
        let src_len = std::fs::metadata(&src).map_err(|e| format!("cannot stat {}: {e}", src.display()))?.len();
        let dest_name = format!("{}.fpsol", spec.id);
        let dest = solutions_dir.join(&dest_name);

        let existing: Option<(i64,)> =
            sqlx::query_as("SELECT file_bytes FROM solutions WHERE id = $1 AND is_featured = true")
                .bind(spec.id)
                .fetch_optional(db)
                .await
                .map_err(|e| format!("seed lookup failed ({})", crate::error::db_error_kind(&e)))?;

        let dest_matches = std::fs::metadata(&dest).map(|m| m.len() == src_len).unwrap_or(false);
        if existing.is_some_and(|(b,)| b as u64 == src_len) && dest_matches {
            seeded += 1;
            continue;
        }

        // Validate the bundled archive's checksum and full tree structure before seeding.
        let src_clone = src.clone();
        let (bytes, sol) = tokio::task::spawn_blocking(move || -> Result<(Vec<u8>, Solution), String> {
            let bytes = std::fs::read(&src_clone).map_err(|e| format!("cannot read {}: {e}", src_clone.display()))?;
            let sol = Solution::from_fpsol_bytes(&bytes)
                .map_err(|e| format!("invalid featured archive {}: {e}", src_clone.display()))?;
            Ok((bytes, sol))
        })
        .await
        .map_err(|e| format!("seed task panicked: {e}"))??;

        let dest_dir = solutions_dir.clone();
        let name_clone = dest_name.clone();
        let bytes_len = bytes.len() as u64;
        tokio::task::spawn_blocking(move || write_atomic(&dest_dir, &name_clone, &bytes))
            .await
            .map_err(|e| format!("seed write panicked: {e}"))??;

        let board_cards = sol.config.board_cards()?;
        let board = cards::cards_to_string(&board_cards);
        let street = street_name(sol.config.starting_street()?);
        let tags: Vec<String> = spec.tags.iter().map(|s| (*s).to_string()).collect();

        sqlx::query(
            "INSERT INTO solutions ( \
                 id, user_id, slug, title, notes, tags, street, board, pot, effective_stack, \
                 payoff_unit, iterations, exploitability_chips, exploitability_pct, root_ev_oop, root_ev_ip, \
                 node_count, has_locks, storage_mode, file_bytes, checkpoint_bytes, is_featured \
             ) VALUES ( \
                 $1, NULL, $2, $3, $4, $5, $6, $7, $8, $9, \
                 $10, $11, $12, $13, $14, $15, \
                 $16, $17, $18, $19, 0, true \
             ) \
             ON CONFLICT (id) DO UPDATE SET \
                 slug = EXCLUDED.slug, \
                 title = EXCLUDED.title, \
                 notes = EXCLUDED.notes, \
                 tags = EXCLUDED.tags, \
                 street = EXCLUDED.street, \
                 board = EXCLUDED.board, \
                 pot = EXCLUDED.pot, \
                 effective_stack = EXCLUDED.effective_stack, \
                 payoff_unit = EXCLUDED.payoff_unit, \
                 iterations = EXCLUDED.iterations, \
                 exploitability_chips = EXCLUDED.exploitability_chips, \
                 exploitability_pct = EXCLUDED.exploitability_pct, \
                 root_ev_oop = EXCLUDED.root_ev_oop, \
                 root_ev_ip = EXCLUDED.root_ev_ip, \
                 node_count = EXCLUDED.node_count, \
                 has_locks = EXCLUDED.has_locks, \
                 storage_mode = EXCLUDED.storage_mode, \
                 file_bytes = EXCLUDED.file_bytes, \
                 is_featured = true, \
                 updated_at = now()",
        )
        .bind(spec.id)
        .bind(spec.slug)
        .bind(spec.title)
        .bind(spec.notes)
        .bind(&tags)
        .bind(street)
        .bind(&board)
        .bind(sol.config.starting_pot)
        .bind(sol.config.effective_stack)
        .bind(&sol.meta.payoff_unit)
        .bind(sol.meta.iterations as i64)
        .bind(sol.meta.exploitability_chips)
        .bind(sol.meta.exploitability_pct_of_pot)
        .bind(sol.meta.root_evs.zero_sum[0])
        .bind(sol.meta.root_evs.zero_sum[1])
        .bind(sol.node_count as i32)
        .bind(!sol.config.locks.is_empty())
        .bind(spec.storage_mode.as_str())
        .bind(bytes_len as i64)
        .execute(db)
        .await
        .map_err(|e| format!("seed upsert failed ({})", crate::error::db_error_kind(&e)))?;

        tracing::info!(
            slug = spec.slug,
            id = %spec.id,
            bytes = bytes_len,
            exploitability_pct = sol.meta.exploitability_pct_of_pot,
            "seeded featured example solution"
        );
        seeded += 1;
    }

    Ok(seeded)
}

async fn remove_if_exists(path: &Path) {
    match tokio::fs::remove_file(path).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(path = %path.display(), error = %e, "could not remove storage file"),
    }
}
