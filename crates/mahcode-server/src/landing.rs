//! The one page the daemon serves to a browser.
//!
//! mahcode is used through its app; the daemon carries no web interface. `/`
//! answers with a small static page that says so. It has no script and loads
//! nothing.
//!
//! Routing rules for every request that matched no API route:
//! - `GET`/`HEAD` of `/` → the page;
//! - any other path, including every unknown `/api/*` route → `404 Not Found`;
//! - another method outside `/api` → `405 Method Not Allowed`.
//!
//! No files are read for any path, so there is nothing to traverse. The page
//! needs no API token: it holds no secrets.

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{Method, StatusCode, Uri};
use axum::response::Response;

/// The page served on `/`.
pub(crate) const PAGE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>mahcode daemon</title>
<style>
body{font-family:system-ui,sans-serif;max-width:40rem;margin:4rem auto;padding:0 1rem;line-height:1.5}
</style>
</head>
<body>
<h1>mahcode daemon running</h1>
<p>This is the server. Its API is under <code>/api</code>.</p>
<p>To use it, get the mahcode app:
<a href="https://github.com/mahcodeorg/mahcode/releases/latest">github.com/mahcodeorg/mahcode/releases</a>.</p>
</body>
</html>
"#;

/// Answer a request that matched no API route (see the module docs).
pub async fn landing_handler(method: Method, uri: Uri) -> Response {
    let path = uri.path();
    if path == "/api" || path.starts_with("/api/") {
        return status_only(StatusCode::NOT_FOUND);
    }
    if method != Method::GET && method != Method::HEAD {
        return status_only(StatusCode::METHOD_NOT_ALLOWED);
    }
    if path != "/" {
        return status_only(StatusCode::NOT_FOUND);
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(CACHE_CONTROL, "no-cache")
        .header(CONTENT_SECURITY_POLICY, crate::security_headers::HTML_CSP)
        .body(Body::from(PAGE_HTML))
        .expect("landing page response is valid")
}

fn status_only(status: StatusCode) -> Response {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(status.canonical_reason().unwrap_or("error")))
        .expect("status response is valid")
}
