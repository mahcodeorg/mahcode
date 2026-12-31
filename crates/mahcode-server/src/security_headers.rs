//! Security response headers applied to every daemon response.
//!
//! - `X-Content-Type-Options: nosniff`
//! - `Referrer-Policy: no-referrer`
//! - `X-Frame-Options: DENY`
//! - `Content-Security-Policy: frame-ancestors 'none'` unless the handler
//!   already set a fuller policy (the page from [`crate::landing`] uses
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

/// Content-Security-Policy of the daemon's one HTML page: its inline style and
/// nothing else.
pub(crate) const HTML_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; \
base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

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
