//! Super-admin (`owner` role) operational routes (`D-14`):
//! - `GET /api/v1/admin/overview`
//! - `PATCH /api/v1/admin/users/{id}/access`
//!
//! Strictly gated by [`RequireOwner`] (`401` if signed out, `403` for non-owners).

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::{is_entitled, RequireOwner};
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::state::AppState;

#[derive(Serialize)]
pub struct AdminUserRow {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub subscription_status: String,
    pub can_solve: bool,
    pub solution_count: u64,
    pub storage_bytes: u64,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct AdminOverviewResponse {
    pub total_users: u64,
    pub owner_users: u64,
    pub active_subscriptions: u64,
    pub private_solutions: u64,
    pub featured_solutions: u64,
    pub total_solution_bytes: u64,
    pub total_checkpoint_bytes: u64,
    pub total_jobs: u64,
    pub active_solves: usize,
    pub queued_solves: usize,
    pub users: Vec<AdminUserRow>,
}

#[derive(sqlx::FromRow)]
struct UserAggRow {
    id: Uuid,
    email: String,
    display_name: String,
    role: String,
    subscription_status: String,
    solution_count: i64,
    storage_bytes: i64,
    created_at: DateTime<Utc>,
}

fn no_store_json<T: Serialize>(status: StatusCode, value: &T) -> Response {
    let mut resp = (status, Json(value)).into_response();
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// `GET /api/v1/admin/overview`: privacy-safe operational totals and user directory for super admins.
pub async fn overview(State(state): State<AppState>, _owner: RequireOwner) -> ApiResult<Response> {
    let db = state.db();
    let cfg = state.config();

    let (total_users, owner_users): (i64, i64) =
        sqlx::query_as("SELECT count(*), count(*) FILTER (WHERE role = 'owner') FROM users")
            .fetch_one(db)
            .await
            .map_err(ApiError::db)?;

    let (active_subscriptions,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM subscriptions WHERE status IN ('active', 'trialing')")
            .fetch_one(db)
            .await
            .map_err(ApiError::db)?;

    let (private_solutions, featured_solutions, sol_bytes, ckpt_bytes): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE NOT is_featured), \
                count(*) FILTER (WHERE is_featured), \
                COALESCE(SUM(file_bytes), 0)::bigint, \
                COALESCE(SUM(checkpoint_bytes), 0)::bigint \
         FROM solutions",
    )
    .fetch_one(db)
    .await
    .map_err(ApiError::db)?;

    let (total_jobs,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM solve_jobs").fetch_one(db).await.map_err(ApiError::db)?;

    let rows = sqlx::query_as::<_, UserAggRow>(
        "SELECT u.id, u.email, u.display_name, u.role, \
                COALESCE(sub.status, 'none') AS subscription_status, \
                COUNT(sol.id) FILTER (WHERE NOT sol.is_featured)::bigint AS solution_count, \
                COALESCE(SUM(sol.file_bytes + sol.checkpoint_bytes) FILTER (WHERE NOT sol.is_featured), 0)::bigint AS storage_bytes, \
                u.created_at \
         FROM users u \
         LEFT JOIN subscriptions sub ON sub.user_id = u.id \
         LEFT JOIN solutions sol ON sol.user_id = u.id \
         GROUP BY u.id, sub.status \
         ORDER BY u.created_at DESC \
         LIMIT 100",
    )
    .fetch_all(db)
    .await
    .map_err(ApiError::db)?;

    let users: Vec<AdminUserRow> = rows
        .into_iter()
        .map(|r| {
            let role = if cfg.is_owner_email(&r.email) { "owner".to_string() } else { r.role };
            let can_solve = is_entitled(&role, &r.subscription_status);
            AdminUserRow {
                id: r.id,
                email: r.email,
                display_name: r.display_name,
                role,
                subscription_status: r.subscription_status,
                can_solve,
                solution_count: r.solution_count.max(0) as u64,
                storage_bytes: r.storage_bytes.max(0) as u64,
                created_at: r.created_at,
            }
        })
        .collect();

    let q = state.jobs().stats();
    Ok(no_store_json(
        StatusCode::OK,
        &AdminOverviewResponse {
            total_users: total_users.max(0) as u64,
            owner_users: owner_users.max(0) as u64,
            active_subscriptions: active_subscriptions.max(0) as u64,
            private_solutions: private_solutions.max(0) as u64,
            featured_solutions: featured_solutions.max(0) as u64,
            total_solution_bytes: sol_bytes.max(0) as u64,
            total_checkpoint_bytes: ckpt_bytes.max(0) as u64,
            total_jobs: total_jobs.max(0) as u64,
            active_solves: q.active_solves,
            queued_solves: q.queued_solves,
            users,
        },
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateUserAccessRequest {
    pub subscription_status: String,
}

/// `PATCH /api/v1/admin/users/{id}/access`: allows the super admin to grant or revoke
/// complimentary solving access (`active` | `trialing` | `none`) for any user account.
pub async fn update_user_access(
    State(state): State<AppState>,
    _owner: RequireOwner,
    Path(user_id): Path<Uuid>,
    ApiJson(req): ApiJson<UpdateUserAccessRequest>,
) -> ApiResult<Response> {
    if state.config().candidate {
        return Err(ApiError::unavailable("not_accepting", "candidate mode is read-only"));
    }
    let status = req.subscription_status.trim().to_ascii_lowercase();
    if !matches!(status.as_str(), "active" | "trialing" | "none") {
        return Err(ApiError::invalid_config("subscription_status must be `active`, `trialing`, or `none`"));
    }

    let db = state.db();
    let user: Option<(Uuid, String, String, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, email, display_name, role, created_at FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(db)
            .await
            .map_err(ApiError::db)?;
    let Some((id, email, display_name, role, created_at)) = user else {
        return Err(ApiError::not_found("user"));
    };

    sqlx::query(
        "INSERT INTO subscriptions (user_id, status, updated_at) \
         VALUES ($1, $2, now()) \
         ON CONFLICT (user_id) DO UPDATE SET status = EXCLUDED.status, updated_at = now()",
    )
    .bind(id)
    .bind(&status)
    .execute(db)
    .await
    .map_err(ApiError::db)?;

    let (sol_count, storage_bytes): (i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint, COALESCE(SUM(file_bytes + checkpoint_bytes), 0)::bigint \
         FROM solutions WHERE NOT is_featured AND user_id = $1",
    )
    .bind(id)
    .fetch_one(db)
    .await
    .map_err(ApiError::db)?;

    let effective_role = if state.config().is_owner_email(&email) { "owner".to_string() } else { role };
    let can_solve = is_entitled(&effective_role, &status);

    Ok(no_store_json(
        StatusCode::OK,
        &AdminUserRow {
            id,
            email,
            display_name,
            role: effective_role,
            subscription_status: status,
            can_solve,
            solution_count: sol_count.max(0) as u64,
            storage_bytes: storage_bytes.max(0) as u64,
            created_at,
        },
    ))
}
