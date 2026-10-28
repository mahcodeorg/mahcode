//! Embedded static Web UI assets with SPA fallback.
//!
//! When the `web-ui` feature is enabled and a frontend bundle exists at
//! `frontend/dist` at build time, those files are embedded via [`rust_embed`]
//! and served by [`static_handler`]. Paths that match no file (client router
//! routes such as `/sessions/123`) fall back to `index.html`. When no bundle
//! is embedded, every request is served the built-in "daemon running" status
//! page with `200 OK`.

use axum::body::Body;
use axum::http::{StatusCode, Uri, header::CONTENT_TYPE};
use axum::response::Response;

/// The default status page served when no Web UI bundle is embedded.
const DEFAULT_HTML: &str =
    "<html><body><h1>mahcode daemon running</h1><p>Web UI bundle not built yet.</p></body></html>";

/// Serve static Web UI assets with SPA fallback.
///
/// - Requests matching an embedded file are served with the `Content-Type`
///   derived from the file extension.
/// - Everything else (e.g. client-router paths like `/sessions/123`) falls
///   back to `index.html` so the single-page application can handle routing.
/// - When no bundle is embedded, the built-in status page is returned with
///   `200 OK`.
pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path();

    // Only non-`/api` requests are served here: unknown `/api/*` paths must
    // keep returning `404 Not Found` from the REST router.
    if path.starts_with("/api") {
        return not_found();
    }

    let relative = path.strip_prefix('/').unwrap_or(path);

    // Reject path traversal attempts hidden in the URI.
    if relative.contains("..") {
        return default_response();
    }

    #[cfg(feature = "web-ui")]
    {
        // Exact file match → serve it with a content type.
        if let Some(content) = FrontendAssets::get(relative) {
            return serve_file(relative, content.data.as_ref());
        }
        // SPA fallback → embedded `index.html` handles client routes.
        if let Some(content) = FrontendAssets::get("index.html") {
            return serve_file("index.html", content.data.as_ref());
        }
    }

    // No bundle embedded (or `index.html` missing) → default status page.
    default_response()
}

/// Build a `200 OK` response holding `data` with a MIME type derived from
/// `path`'s extension.
#[cfg(feature = "web-ui")]
fn serve_file(path: &str, data: &[u8]) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime_type(path))
        .body(Body::from(data.to_vec()))
        .expect("static asset response is valid")
}

/// Built-in status page served when no Web UI bundle is embedded.
fn default_response() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(DEFAULT_HTML))
        .expect("default status page response is valid")
}

/// `404 Not Found` for `/api` paths that reached the static fallback.
fn not_found() -> Response {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::empty())
        .expect("not found response is valid")
}

/// Detect a MIME type from a file extension.
///
/// Covers HTML, JS, CSS, PNG, SVG and JSON; anything else is
/// `application/octet-stream`.
#[cfg(feature = "web-ui")]
fn mime_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("js") => "application/javascript",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// Embedded frontend bundle, compiled in only with the `web-ui` feature and
/// only when `frontend/dist` exists at build time.
///
/// The folder path is relative to this crate's manifest directory
/// (`crates/mahcode-server`), hence `../../frontend/dist` resolves to the
/// workspace's built React SPA bundle.
#[cfg(feature = "web-ui")]
#[derive(rust_embed::RustEmbed)]
#[folder = "../../frontend/dist"]
pub(crate) struct FrontendAssets;
