//! Who is calling, and whether they may use compute and private storage.
//!
//! `selfhost` (D-13/D-14): the single local operator may do everything; jobs and
//! solutions carry no owner. `hosted`: every compute and private endpoint requires a
//! signed-in user with an active subscription or the owner role. Sessions arrive with
//! P1.4; until then a hosted server refuses all of them with `401`, so no public
//! visitor solve can ever run on `feltprep.com`.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use uuid::Uuid;

use crate::config::Mode;
use crate::error::ApiError;
use crate::state::AppState;

/// An entitled caller: allowed to solve and to read their own jobs and solutions.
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
