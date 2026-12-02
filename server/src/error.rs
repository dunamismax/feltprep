//! One JSON error shape for every endpoint:
//! `{"error": {"code": "...", "message": "...", ...details}}`.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub details: Option<Value>,
    pub retry_after_secs: Option<u64>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError { status, code, message: message.into(), details: None, retry_after_secs: None }
    }

    pub fn with_details(mut self, details: Value) -> ApiError {
        self.details = Some(details);
        self
    }

    pub fn invalid_config(message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_config", message)
    }

    pub fn bad_request(message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    pub fn not_found(what: &str) -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, "not_found", format!("{what} not found"))
    }

    pub fn unauthenticated() -> ApiError {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "sign in with Google and hold an active subscription to solve on this server, or self-host FeltPrep free under MIT",
        )
    }

    pub fn forbidden(message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::FORBIDDEN, "forbidden", message)
    }

    pub fn subscription_required() -> ApiError {
        ApiError::new(
            StatusCode::PAYMENT_REQUIRED,
            "subscription_required",
            "an active subscription is required to solve custom spots and save private solutions on this server, or self-host FeltPrep free under MIT",
        )
    }

    pub fn unavailable(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, code, message)
    }

    pub fn rate_limited(retry_after_secs: u64) -> ApiError {
        let mut e = ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "too many requests; slow down");
        e.retry_after_secs = Some(retry_after_secs.max(1));
        e
    }

    pub fn storage_quota_exceeded(used_bytes: u64, needed_bytes: u64, quota_bytes: u64) -> ApiError {
        ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "storage_quota_exceeded",
            format!(
                "storage quota exceeded: using {} MiB of {} MiB, need {} MiB more; delete old solutions to free space",
                used_bytes.div_ceil(1 << 20),
                quota_bytes.div_ceil(1 << 20),
                needed_bytes.div_ceil(1 << 20),
            ),
        )
        .with_details(json!({
            "used_bytes": used_bytes,
            "needed_bytes": needed_bytes,
            "quota_bytes": quota_bytes,
        }))
    }

    pub fn featured_read_only() -> ApiError {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "featured_read_only",
            "bundled featured examples cannot be modified or deleted",
        )
    }

    /// Logs the underlying error by type only (never connection strings or client
    /// data) and returns an opaque 500.
    pub fn internal(context: &str, err: impl std::fmt::Display) -> ApiError {
        tracing::error!(context, error = %err, "internal error");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "internal server error")
    }

    pub fn db(err: sqlx::Error) -> ApiError {
        tracing::error!(kind = db_error_kind(&err), "database error");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "internal server error")
    }
}

/// A short, secret-free label for a database error (no URLs, no row data).
pub fn db_error_kind(err: &sqlx::Error) -> String {
    match err {
        sqlx::Error::Database(e) => format!("database:{}", e.code().unwrap_or_default()),
        sqlx::Error::PoolTimedOut => "pool_timed_out".into(),
        sqlx::Error::PoolClosed => "pool_closed".into(),
        sqlx::Error::Io(_) => "io".into(),
        sqlx::Error::Tls(_) => "tls".into(),
        sqlx::Error::RowNotFound => "row_not_found".into(),
        sqlx::Error::Protocol(_) => "protocol".into(),
        sqlx::Error::Configuration(_) => "configuration".into(),
        _ => "other".into(),
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = Map::new();
        body.insert("code".into(), json!(self.code));
        body.insert("message".into(), json!(self.message));
        if let Some(Value::Object(extra)) = self.details {
            body.extend(extra);
        }
        let mut resp = (self.status, Json(json!({ "error": body }))).into_response();
        if let Some(secs) = self.retry_after_secs {
            if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp
    }
}
