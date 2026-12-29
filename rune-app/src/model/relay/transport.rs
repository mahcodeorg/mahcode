//! `ureq` middleware that forwards every `/api/*` request through a [`RelayChannel`].
//!
//! Never calls `next.handle`, so nothing ever connects directly to the relay's base URL.
//! Does not hold an [`AuthGate`] permit across the channel call (the channel worker itself calls
//! `gate.enter()`); instead reports daemon 401/429 responses via [`AuthGate::report_response`].

use std::fmt;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use super::channel::RelayChannel;
use crate::model::auth::AuthGate;

const NORMAL_TIMEOUT: Duration = Duration::from_secs(30);
const FORK_TIMEOUT: Duration = Duration::from_secs(60);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(130);

#[derive(Debug)]
struct RelayBlocked(String);

impl fmt::Display for RelayBlocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RelayBlocked {}

fn blocked(message: impl Into<String>) -> ureq::Error {
    ureq::Error::Other(Box::new(RelayBlocked(message.into())))
}

fn timeout_for(method: &str, path_and_query: &str) -> Duration {
    let path = path_and_query
        .split('?')
        .next()
        .unwrap_or(path_and_query);
    if matches!(method, "POST" | "PUT")
        && (path.contains("/uploads") || path.contains("/attachments"))
    {
        UPLOAD_TIMEOUT
    } else if method == "POST" && path.ends_with("/fork") {
        FORK_TIMEOUT
    } else {
        NORMAL_TIMEOUT
    }
}

/// Terminal `ureq` middleware that routes requests strictly through `channel`.
pub struct RelayTransport {
    base: String,
    channel: Arc<RelayChannel>,
    gate: Arc<AuthGate>,
}

impl RelayTransport {
    pub fn new(base: String, channel: Arc<RelayChannel>, gate: Arc<AuthGate>) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
            channel,
            gate,
        }
    }
}

impl ureq::middleware::Middleware for RelayTransport {
    fn handle(
        &self,
        request: ureq::http::Request<ureq::SendBody>,
        _next: ureq::middleware::MiddlewareNext,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let full_url = request.uri().to_string();
        let Some(rest) = full_url.strip_prefix(&self.base) else {
            return Err(blocked("Request URL does not match relay server"));
        };
        if !rest.starts_with("/api/") {
            return Err(blocked("Refusing non-API request through relay"));
        }
        let method = request.method().as_str().to_owned();
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .filter_map(|(k, v)| {
                let name = k.as_str().to_ascii_lowercase();
                if name == "authorization" {
                    return None;
                }
                v.to_str().ok().map(|val| (name, val.to_owned()))
            })
            .collect();
        let (_, send_body) = request.into_parts();
        let mut body_bytes = Vec::new();
        send_body
            .into_reader()
            .read_to_end(&mut body_bytes)
            .map_err(|e| blocked(format!("Failed to read request body: {e}")))?;
        let body = if body_bytes.is_empty() {
            None
        } else {
            Some(body_bytes)
        };

        let timeout = timeout_for(&method, rest);
        let resp = self
            .channel
            .request_timeout(&method, rest, &headers, body, timeout)
            .map_err(blocked)?;

        if resp.status == 401 || resp.status == 429 {
            let retry_after = resp
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
                .map(|(_, v)| v.as_str());
            self.gate.report_response(resp.status, retry_after);
        }

        let content_type = resp
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.as_str());
        let mut body_builder = ureq::Body::builder();
        if let Some(ct) = content_type {
            body_builder = body_builder.mime_type(ct);
        }
        let ureq_body = body_builder.data(resp.body);

        let mut builder = ureq::http::Response::builder().status(resp.status);
        for (name, value) in &resp.headers {
            if let (Ok(hname), Ok(hval)) = (
                ureq::http::header::HeaderName::from_bytes(name.as_bytes()),
                ureq::http::header::HeaderValue::from_str(value),
            ) {
                builder = builder.header(hname, hval);
            }
        }
        builder
            .body(ureq_body)
            .map_err(|e| blocked(format!("Invalid relay response: {e}")))
    }
}

/// Terminal middleware for a relay server whose secrets are still loading or unreadable.
/// Waits on the gate (never hits the network) and returns the gate's error once rejected/closed.
pub struct HeldRelayTransport {
    gate: Arc<AuthGate>,
}

impl HeldRelayTransport {
    pub fn new(gate: Arc<AuthGate>) -> Self {
        Self { gate }
    }
}

impl ureq::middleware::Middleware for HeldRelayTransport {
    fn handle(
        &self,
        _request: ureq::http::Request<ureq::SendBody>,
        _next: ureq::middleware::MiddlewareNext,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        match self.gate.enter() {
            Ok(_) => Err(blocked("Relay credentials are not ready")),
            Err(msg) => Err(blocked(msg)),
        }
    }
}
