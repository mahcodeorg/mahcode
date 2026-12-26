//! Cross-origin access for standalone clients (Capacitor/Android, Vite dev).
//!
//! The native macOS app ([`MAC_APP_ORIGIN`]) is always allowed.
//!
//! The daemon normally rejects cross-origin browser requests to `/api/ws` and
//! unsafe methods (see [`crate::api_auth::require_bearer`]). Operators can
//! opt specific origins in with `MAHCODE_ALLOWED_ORIGINS`, a comma-separated
//! list of exact origins such as
//! `https://localhost,capacitor://localhost,http://localhost:5173`. Custom
//! schemes match exactly too.
//!
//! `*` means "any origin" and is honored **only when an API token is
//! configured**: a wildcard without a token would let every web page the user
//! visits drive the local daemon. Origins not on the list keep today's
//! behavior (403 for `/api/ws` and unsafe methods, no CORS headers).
//!
//! Browsers cannot set `Authorization` on a WebSocket handshake, so `/api/ws`
//! also accepts the bearer token as a `Sec-WebSocket-Protocol` entry
//! `mahcode.bearer.<token>` (sent alongside `mahcode.v1`, which the server
//! echoes). Query-string tokens (`?access_token=`) are deliberately **not**
//! accepted: query strings end up in proxy and ingress access logs.

use axum::body::Body;
use axum::http::{
    HeaderMap, HeaderValue, Request, StatusCode,
    header::{
        ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
        ACCESS_CONTROL_MAX_AGE, AUTHORIZATION, ORIGIN, SEC_WEBSOCKET_PROTOCOL, VARY,
    },
};
use axum::response::{IntoResponse, Response};

/// Origin of the native macOS app, allowed without configuration so it reaches
/// the daemon on the same Mac. No web page can have this origin, and a local
/// program can call the daemon without any. Token rules apply to it as to every
/// allowlisted origin.
pub const MAC_APP_ORIGIN: &str = "mahcode-app://app";

/// Environment variable holding the comma-separated origin allowlist.
pub const ALLOWED_ORIGINS_ENV: &str = "MAHCODE_ALLOWED_ORIGINS";
/// WebSocket subprotocol the daemon speaks and echoes on upgrade.
pub const WS_PROTOCOL: &str = "mahcode.v1";
/// Prefix of the WebSocket subprotocol entry that carries the bearer token.
pub const WS_BEARER_PROTOCOL_PREFIX: &str = "mahcode.bearer.";

/// Exact-match origin allowlist parsed from [`ALLOWED_ORIGINS_ENV`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AllowedOrigins {
    any: bool,
    exact: Vec<String>,
}

impl AllowedOrigins {
    /// Parse a comma-separated list; blank entries and trailing `/` are ignored.
    pub fn parse(raw: &str) -> Self {
        let mut origins = Self::default();
        for entry in raw
            .split(',')
            .map(|entry| entry.trim().trim_end_matches('/'))
        {
            match entry {
                "" => {}
                "*" => origins.any = true,
                origin => origins.exact.push(origin.to_ascii_lowercase()),
            }
        }
        origins
    }

    /// Read [`ALLOWED_ORIGINS_ENV`], on top of [`MAC_APP_ORIGIN`].
    pub fn from_env() -> Self {
        Self::parse(&std::env::var(ALLOWED_ORIGINS_ENV).unwrap_or_default()).with_mac_app()
    }

    /// Also allow the native macOS app.
    pub fn with_mac_app(mut self) -> Self {
        if !self.exact.iter().any(|origin| origin == MAC_APP_ORIGIN) {
            self.exact.push(MAC_APP_ORIGIN.to_string());
        }
        self
    }

    /// Whether no origin is allowlisted.
    pub fn is_empty(&self) -> bool {
        !self.any && self.exact.is_empty()
    }

    /// Whether `origin` is allowlisted. `*` only counts with a token.
    pub(crate) fn allows(&self, origin: &str, token_configured: bool) -> bool {
        let origin = origin.trim().trim_end_matches('/');
        if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
            return false;
        }
        self.any && token_configured
            || self
                .exact
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(origin))
    }
}

/// The `Origin` header value when it is allowlisted for this request.
pub(crate) fn allowlisted_origin(
    origins: &AllowedOrigins,
    headers: &HeaderMap,
    token_configured: bool,
) -> Option<HeaderValue> {
    let value = headers.get(ORIGIN)?;
    let origin = value.to_str().ok()?;
    origins
        .allows(origin, token_configured)
        .then(|| value.clone())
}

/// `204` answer to a CORS preflight from an allowlisted origin.
pub(crate) fn preflight_response(origin: HeaderValue) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let headers = response.headers_mut();
    headers.insert(
        ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
    );
    headers.insert(
        ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
    headers.insert(ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    with_allow_origin(response, origin)
}

/// Add `Access-Control-Allow-Origin` and `Vary: Origin` to `response`.
pub(crate) fn with_allow_origin(mut response: Response, origin: HeaderValue) -> Response {
    let headers = response.headers_mut();
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    headers.append(VARY, HeaderValue::from_static("Origin"));
    response
}

/// Whether `path` is a daemon WebSocket endpoint that accepts `Sec-WebSocket-Protocol` bearer auth.
pub(crate) fn is_ws_auth_path(path: &str) -> bool {
    path == "/api/ws" || (path.starts_with("/api/terminals/") && path.ends_with("/ws"))
}

/// Every bearer candidate the request carries: the `Authorization` header,
/// plus the WebSocket subprotocol on `/api/ws` and `/api/terminals/{id}/ws`.
pub(crate) fn bearer_candidates(request: &Request<Body>) -> Vec<String> {
    let mut candidates: Vec<String> = request
        .headers()
        .get_all(AUTHORIZATION)
        .iter()
        .filter_map(|header| {
            header
                .to_str()
                .ok()?
                .strip_prefix("Bearer ")
                .map(str::to_owned)
        })
        .collect();
    if is_ws_auth_path(request.uri().path()) {
        candidates.extend(websocket_protocol_tokens(request.headers()));
    }
    candidates
}

fn websocket_protocol_tokens(headers: &HeaderMap) -> impl Iterator<Item = String> + '_ {
    headers
        .get_all(SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|header| header.split(','))
        .filter_map(|protocol| protocol.trim().strip_prefix(WS_BEARER_PROTOCOL_PREFIX))
        .map(str::to_owned)
}
