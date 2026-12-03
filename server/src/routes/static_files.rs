//! `--static-dir` serving of the SvelteKit static bundle for local and Docker runs
//! (Caddy serves it directly on `ubuntu-vm`).
//!
//! Resolution order for `/a/b`: `a/b`, `a/b.html`, `a/b/index.html`, then the SPA
//! fallback `200.html` (adapter-static's `fallback`). Paths with `..`, backslashes or
//! NUL never touch the filesystem.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;
use crate::state::AppState;

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Maps a URL path to a safe relative path, or `None` for anything suspicious.
fn safe_relative(url_path: &str) -> Option<PathBuf> {
    let trimmed = url_path.trim_start_matches('/');
    if trimmed.contains('\\') || trimmed.contains('\0') {
        return None;
    }
    let rel = PathBuf::from(trimmed);
    rel.components().all(|c| matches!(c, Component::Normal(_))).then_some(rel)
}

async fn read_file(path: &Path) -> Option<Vec<u8>> {
    match tokio::fs::metadata(path).await {
        Ok(m) if m.is_file() => tokio::fs::read(path).await.ok(),
        _ => None,
    }
}

pub async fn serve(State(state): State<AppState>, req: Request) -> Response {
    let path = req.uri().path();
    if path.starts_with("/api/") || path == "/api" {
        return ApiError::not_found("endpoint").into_response();
    }
    let Some(root) = state.config().static_dir.clone() else {
        return ApiError::not_found("endpoint").into_response();
    };
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", "method not allowed")
            .into_response();
    }
    let Some(rel) = safe_relative(path) else {
        return ApiError::not_found("file").into_response();
    };
    let mut candidates = Vec::new();
    if rel.as_os_str().is_empty() {
        candidates.push(root.join("index.html"));
    } else {
        candidates.push(root.join(&rel));
        candidates.push(root.join(format!("{}.html", rel.display())));
        candidates.push(root.join(&rel).join("index.html"));
    }
    candidates.push(root.join("200.html"));
    for file in candidates {
        if let Some(bytes) = read_file(&file).await {
            let immutable = path.starts_with("/_app/immutable/");
            let mut resp = Response::new(Body::from(bytes));
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&file)));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(if immutable { "public, max-age=31536000, immutable" } else { "no-cache" }),
            );
            return resp;
        }
    }
    ApiError::not_found("file").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_and_odd_paths_are_refused() {
        assert_eq!(safe_relative("/style"), Some(PathBuf::from("style")));
        assert_eq!(safe_relative("/"), Some(PathBuf::new()));
        assert!(safe_relative("/../etc/passwd").is_none());
        assert!(safe_relative("/a/../../b").is_none());
        assert!(safe_relative("/a\\b").is_none());
        assert!(safe_relative("/./a").is_none(), "a leading `.` is refused, not normalized");
    }
}
