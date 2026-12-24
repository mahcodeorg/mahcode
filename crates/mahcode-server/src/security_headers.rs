//! Security response headers applied to every daemon response.
//!
//! - `X-Content-Type-Options: nosniff`
//! - `Referrer-Policy: no-referrer`
//! - `X-Frame-Options: DENY`
//! - `Content-Security-Policy: frame-ancestors 'none'` unless the handler
//!   already set a fuller policy (HTML pages from [`crate::assets`] use
//!   [`HTML_CSP`]).
//! - `Strict-Transport-Security` only when the request reached a trusted
//!   proxy over HTTPS (see [`crate::client_ip::TrustedProxies`]); the daemon
//!   itself has no TLS listener.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    CONTENT_SECURITY_POLICY, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS,
    X_FRAME_OPTIONS,
};
use axum::http::{HeaderValue, Request};
use axum::middleware::Next;
use axum::response::Response;

use crate::client_ip::{TrustedProxies, peer_ip};

/// Content-Security-Policy for the embedded Web UI and the status page.
///
/// Verified against the Vite bundle: `index.html` loads one module script and
/// one stylesheet from `./assets/`, has no inline scripts, and uses a
/// `data:` favicon. React sets inline `style` attributes, hence
/// `'unsafe-inline'` for styles only. The 3D character viewer needs
/// `'wasm-unsafe-eval'` (mesh decoder; WebAssembly only, not `eval`) and
/// `blob:` in `connect-src` (textures unpacked from the downloaded model).
pub(crate) const HTML_CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self' data:; \
connect-src 'self' blob: https: wss: http://localhost:* http://127.0.0.1:* ws://localhost:* \
ws://127.0.0.1:*; object-src 'none'; base-uri 'none'; form-action 'none'; \
frame-ancestors 'none'";

/// Baseline policy for non-HTML responses.
pub(crate) const BASE_CSP: &str = "frame-ancestors 'none'";

/// HSTS value sent on HTTPS requests.
pub(crate) const HSTS: &str = "max-age=31536000";

/// Middleware adding the headers described in the module docs.
pub(crate) async fn security_headers(
    State(trusted): State<Arc<TrustedProxies>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let https = trusted.forwarded_https(peer_ip(&request), request.headers());
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if !headers.contains_key(CONTENT_SECURITY_POLICY) {
        headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(BASE_CSP));
    }
    if https {
        headers.insert(STRICT_TRANSPORT_SECURITY, HeaderValue::from_static(HSTS));
    }
    response
}
