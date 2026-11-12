//! Embedded Web UI assets with SPA fallback.
//!
//! The React SPA in `frontend/` is built by Vite into `frontend/dist` and
//! embedded into the daemon with [`rust_embed`]. The folder is optional at
//! compile time (`allow_missing`): on a checkout where the bundle was never
//! built, the daemon still compiles and serves a small status page explaining
//! how to build it.
//!
//! In release builds the files are compiled into the binary. In debug builds
//! `rust-embed` reads them from `frontend/dist` on disk at request time, so a
//! `npm run build` is picked up by a running debug daemon without recompiling.
//!
//! Routing rules for every request that matched no API route:
//! - `/api` and `/api/*` → `404 Not Found` (unknown API routes stay errors);
//! - paths containing traversal or encoded separators → `404 Not Found`;
//! - `/`, `/index.html` and client routes (no file extension) → `index.html`,
//!   or the status page when no bundle is embedded;
//! - another embedded file → served with an extension-based `Content-Type`;
//! - a missing path that looks like a file (last segment has a `.`) → `404`.
//!
//! Static files never require the API token: they contain no secrets, and the
//! SPA asks for the token before calling the protected API.

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{Method, StatusCode, Uri};
use axum::response::Response;

/// Embedded frontend bundle (`frontend/dist`, relative to this crate).
#[derive(rust_embed::RustEmbed)]
#[folder = "../../frontend/dist"]
#[allow_missing = true]
pub(crate) struct FrontendAssets;

/// `Cache-Control` for content-hashed files under `assets/`.
pub(crate) const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// `Cache-Control` for everything whose name does not change between builds.
pub(crate) const CACHE_REVALIDATE: &str = "no-cache";

/// Status page served when the daemon was built without a Web UI bundle.
pub(crate) const MISSING_BUNDLE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>mahcode daemon</title>
<style>
body{font-family:system-ui,sans-serif;max-width:40rem;margin:4rem auto;padding:0 1rem;line-height:1.5}
pre{background:rgba(127,127,127,.15);padding:.75rem 1rem;border-radius:6px;overflow-x:auto}
</style>
</head>
<body>
<h1>mahcode daemon running</h1>
<p>The Web UI bundle is not built, so this daemon was compiled without it.
The API is available under <code>/api</code>.</p>
<p>Build the frontend, then rebuild the daemon:</p>
<pre>cd frontend &amp;&amp; npm ci &amp;&amp; npm run build
cd .. &amp;&amp; ./scripts/daemon.sh build</pre>
</body>
</html>
"#;

/// Environment variable that turns the embedded Web UI off. Set it to `0`,
/// `false`, `off` or `no` on an API-only deployment (e.g. a public cloud
/// daemon used only by the native apps): every non-API path then answers a
/// bare `404` and no HTML is served. Anything else, or unset, keeps it on.
pub const WEB_UI_ENV: &str = "MAHCODE_WEB_UI";

/// Parse a [`WEB_UI_ENV`] value; `None` (unset) means enabled.
pub fn web_ui_enabled_from(raw: Option<&str>) -> bool {
    !matches!(
        raw.map(|value| value.trim().to_ascii_lowercase()).as_deref(),
        Some("0" | "false" | "off" | "no" | "disabled")
    )
}

/// Whether the Web UI is enabled by [`WEB_UI_ENV`].
pub fn web_ui_enabled() -> bool {
    web_ui_enabled_from(std::env::var(WEB_UI_ENV).ok().as_deref())
}

/// Fallback for API-only daemons: everything outside the API routes is `404`.
pub async fn api_only_handler() -> Response {
    status_only(StatusCode::NOT_FOUND)
}

/// Serve the embedded Web UI (see the module docs for the routing rules).
pub async fn static_handler(method: Method, uri: Uri) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return status_only(StatusCode::NOT_FOUND);
    }
    if method != Method::GET && method != Method::HEAD {
        return status_only(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some(relative) = sanitize_path(path) else {
        return status_only(StatusCode::NOT_FOUND);
    };
    if !relative.is_empty() && relative != "index.html" {
        if let Some(file) = FrontendAssets::get(relative) {
            return file_response(relative, file.data);
        }
        if looks_like_file(relative) {
            return status_only(StatusCode::NOT_FOUND);
        }
    }
    match FrontendAssets::get("index.html") {
        Some(index) => file_response("index.html", index.data),
        None => missing_bundle_response(),
    }
}

/// Whether a Web UI bundle is available to serve.
pub fn web_ui_available() -> bool {
    FrontendAssets::get("index.html").is_some()
}

/// Strip the leading `/` and reject traversal and encoded path tricks.
///
/// Returns `None` for `..`/`.` segments, backslashes, NUL bytes, and
/// percent-encoded `.`, `/` or `\` (none of which a Vite bundle produces).
pub(crate) fn sanitize_path(path: &str) -> Option<&str> {
    let relative = path.trim_start_matches('/');
    let lower = relative.to_ascii_lowercase();
    if relative.contains(['\\', '\0'])
        || ["%2e", "%2f", "%5c", "%00"]
            .iter()
            .any(|encoded| lower.contains(encoded))
    {
        return None;
    }
    if relative
        .split('/')
        .any(|segment| segment == ".." || segment == ".")
    {
        return None;
    }
    Some(relative)
}

/// Whether the last path segment has an extension (`app.js`, `logo.svg`).
fn looks_like_file(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'))
}

/// MIME type for a file name, derived from its extension.
pub(crate) fn content_type(path: &str) -> &'static str {
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// `Cache-Control` value: hashed `assets/*` files are immutable, everything
/// else (notably `index.html`) must be revalidated so new builds show up.
pub(crate) fn cache_control(path: &str) -> &'static str {
    if path.starts_with("assets/") {
        CACHE_IMMUTABLE
    } else {
        CACHE_REVALIDATE
    }
}

fn file_response(path: &str, data: std::borrow::Cow<'static, [u8]>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, content_type(path))
        .header(CACHE_CONTROL, cache_control(path));
    if content_type(path).starts_with("text/html") {
        builder = builder.header(CONTENT_SECURITY_POLICY, crate::security_headers::HTML_CSP);
    }
    builder
        .body(Body::from(data))
        .expect("static asset response is valid")
}

fn missing_bundle_response() -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(CACHE_CONTROL, CACHE_REVALIDATE)
        .header(CONTENT_SECURITY_POLICY, crate::security_headers::HTML_CSP)
        .body(Body::from(MISSING_BUNDLE_HTML))
        .expect("status page response is valid")
}

fn status_only(status: StatusCode) -> Response {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(status.canonical_reason().unwrap_or("error")))
        .expect("status response is valid")
}
