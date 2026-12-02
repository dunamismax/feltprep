//! Who is calling, and whether they may use compute and private storage.
//!
//! `selfhost` (D-13/D-14): the single local operator may do everything; jobs and
//! solutions carry no owner. `hosted`: every compute and private endpoint requires a
//! signed-in user with an active subscription or the owner role. Sessions arrive with
//! P1.4; until then a hosted server refuses all of them with `401`, so no public
//! visitor solve can ever run on `feltprep.com`.
//!
//! Public read endpoints use [`Viewer`]: in `hosted` mode an unauthenticated caller may
//! read only bundled `is_featured = true` examples (`D-5`), never unowned private rows.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use uuid::Uuid;

use crate::config::Mode;
use crate::error::ApiError;
use crate::state::AppState;

/// An entitled caller: allowed to solve and to read/mutate their own jobs and solutions.
#[derive(Clone, Copy, Debug)]
pub struct Entitled {
    /// Owning user, or `None` for the self-hosted operator.
    pub user_id: Option<Uuid>,
}

impl FromRequestParts<AppState> for Entitled {
    type Rejection = ApiError;

    async fn from_request_parts(_parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.config().mode {
            Mode::Selfhost => Ok(Entitled { user_id: None }),
            Mode::Hosted => Err(ApiError::unauthenticated()),
        }
    }
}

/// A read-only viewer for solution library and inspection routes.
///
/// Always allowed to inspect `is_featured = true` examples; private solutions require
/// either `can_read_unowned` (self-host operator) or a matching `user_id`.
#[derive(Clone, Copy, Debug)]
pub struct Viewer {
    pub user_id: Option<Uuid>,
    pub can_read_unowned: bool,
}

impl Viewer {
    pub fn can_access_solution(self, is_featured: bool, owner: Option<Uuid>) -> bool {
        if is_featured {
            return true;
        }
        match (self.user_id, owner) {
            (Some(uid), Some(o)) => uid == o,
            (None, None) => self.can_read_unowned,
            _ => false,
        }
    }
}

impl FromRequestParts<AppState> for Viewer {
    type Rejection = ApiError;

    async fn from_request_parts(_parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        match state.config().mode {
            Mode::Selfhost => Ok(Viewer { user_id: None, can_read_unowned: true }),
            // Sessions arrive in P1.4; until then hosted callers see featured examples only.
            Mode::Hosted => Ok(Viewer { user_id: None, can_read_unowned: false }),
        }
    }
}
