//! Fallback handler for unknown and non-API routes.
//!
//! `mahcode-server` is a headless API + WebSocket daemon for `mahcode-tui` and
//! MCP clients. Any request that does not match a registered `/api/*` route
//! returns `404 Not Found`.

use axum::body::Body;
use axum::http::{StatusCode, Uri, header::CONTENT_TYPE};
use axum::response::Response;

/// Return `404 Not Found` for any non-matching route.
pub async fn static_handler(_uri: Uri) -> Response {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("not found"))
        .expect("not found response is valid")
}
