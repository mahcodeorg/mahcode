//! Loopback HTTP dispatch of inner `http_request` messages (design §5, §6.3).

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::relay_proto::ids::{b64std, b64std_decode};
use crate::relay_proto::inner::{Headers, Inner};

/// Header carrying the device id on loopback requests.
pub const RELAY_DEVICE_HEADER: &str = "x-mahcode-relay-device";
const MAX_REQUEST_BODY: usize = 4 * 1024 * 1024;
const MAX_RESPONSE_BODY: usize = 16 * 1024 * 1024;
const MAX_PATH: usize = 8 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const REQUEST_HEADERS: [&str; 5] = [
    "accept",
    "accept-language",
    "content-type",
    "if-none-match",
    "if-modified-since",
];
const RESPONSE_HEADERS: [&str; 7] = [
    "content-type",
    "cache-control",
    "etag",
    "last-modified",
    "retry-after",
    "content-disposition",
    "www-authenticate",
];

/// Everything a session needs to call its own daemon.
#[derive(Clone)]
pub struct ProxyCtx {
    pub(crate) client: reqwest::Client,
    /// `host:port` of the listener.
    pub(crate) loopback: String,
    pub(crate) token: String,
    pub(crate) device_id: String,
}

impl ProxyCtx {
    /// Build a context; the HTTP client never uses proxies.
    pub fn new(loopback: &str, token: &str, device_id: &str) -> Self {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            client,
            loopback: loopback.to_string(),
            token: token.to_string(),
            device_id: device_id.to_string(),
        }
    }
}

fn percent_decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = segment.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Path rules of design §5: `/api/` prefix, ≤ 8 KiB, no `#`/`\`, no empty or dot segments.
pub fn valid_path(path: &str) -> bool {
    if !path.starts_with("/api/") || path.len() > MAX_PATH || path.contains(['#', '\\']) {
        return false;
    }
    if path.chars().any(|ch| ch.is_control() || ch == ' ') {
        return false;
    }
    let route = path.split('?').next().unwrap_or_default();
    route[1..].split('/').all(|segment| {
        let decoded = percent_decode(segment);
        !segment.is_empty()
            && !matches!(segment, "." | "..")
            && decoded
                .is_some_and(|d| !matches!(d.as_str(), "." | "..") && !d.contains(['/', '\\']))
    })
}

/// Keep only allow-listed headers (lowercased names).
pub fn filter_headers(headers: &[(String, String)], allowed: &[&str]) -> Headers {
    headers
        .iter()
        .filter(|(name, _)| allowed.iter().any(|a| name.eq_ignore_ascii_case(a)))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.clone()))
        .collect()
}

fn json_response(id: u32, status: u16, error: &str) -> Inner {
    Inner::HttpResponse {
        id,
        status,
        headers: vec![("content-type".into(), "application/json".into())],
        body: Some(serde_json::json!({ "error": error }).to_string()),
        body_b64: None,
    }
}

/// Request timeout: 600 s for `/wait` and `/wait_idle`, 20 min for requests
/// that wait on a utility model (it retries a failing provider), else 120 s.
pub fn timeout_for(path: &str) -> Duration {
    const MODEL_ACTIONS: [&str; 5] = [
        "/compact",
        "/git/commit-message",
        "/git/pr",
        "/handoff",
        "/handoff/stream",
    ];
    let route = path.split('?').next().unwrap_or_default();
    if MODEL_ACTIONS.iter().any(|action| route.ends_with(action)) {
        Duration::from_secs(1200)
    } else if route.ends_with("/wait") || route.ends_with("/wait_idle") {
        Duration::from_secs(600)
    } else {
        DEFAULT_TIMEOUT
    }
}

/// Forward one request to the loopback listener and build the response message.
/// The listener is asked only once one of `slots` is free, so responses cannot
/// pile up unread; `slot` holds it until the caller has queued the response.
/// Long-running requests take none: they would block the others for minutes.
#[allow(clippy::too_many_arguments)]
pub async fn forward(
    ctx: &ProxyCtx,
    slots: &Arc<Semaphore>,
    slot: &mut Option<OwnedSemaphorePermit>,
    id: u32,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: Option<String>,
    body_b64: Option<String>,
) -> Inner {
    if !valid_path(path) {
        return json_response(id, 400, "bad_path");
    }
    let method = match method {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PATCH" => reqwest::Method::PATCH,
        "PUT" => reqwest::Method::PUT,
        "DELETE" => reqwest::Method::DELETE,
        _ => return json_response(id, 405, "bad_method"),
    };
    let bytes = match (body, body_b64) {
        (Some(text), _) => Some(text.into_bytes()),
        (None, Some(encoded)) => match b64std_decode(&encoded) {
            Some(bytes) => Some(bytes),
            None => return json_response(id, 400, "bad_body"),
        },
        (None, None) => None,
    };
    if bytes.as_ref().is_some_and(|b| b.len() > MAX_REQUEST_BODY) {
        return json_response(id, 413, "relay_body_too_large");
    }
    let url = format!("http://{}{path}", ctx.loopback);
    let mut request = ctx
        .client
        .request(method, url)
        .timeout(timeout_for(path))
        .bearer_auth(&ctx.token)
        .header(RELAY_DEVICE_HEADER, &ctx.device_id);
    for (name, value) in filter_headers(headers, &REQUEST_HEADERS) {
        request = request.header(name, value);
    }
    if let Some(bytes) = bytes {
        request = request.body(bytes);
    }
    if timeout_for(path) <= DEFAULT_TIMEOUT {
        *slot = Arc::clone(slots).acquire_owned().await.ok();
    }
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) if error.is_timeout() => return json_response(id, 504, "relay_timeout"),
        Err(_) => return json_response(id, 502, "relay_upstream"),
    };
    let status = response.status().as_u16();
    let response_headers: Headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            Some((name.as_str().to_string(), value.to_str().ok()?.to_string()))
        })
        .collect();
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(chunk) = chunk else {
            return json_response(id, 502, "relay_upstream");
        };
        if body.len() + chunk.len() > MAX_RESPONSE_BODY {
            return json_response(id, 502, "relay_body_too_large");
        }
        body.extend_from_slice(&chunk);
    }
    let headers = filter_headers(&response_headers, &RESPONSE_HEADERS);
    let (body, body_b64) = match String::from_utf8(body) {
        Ok(text) if text.is_empty() => (None, None),
        Ok(text) => (Some(text), None),
        Err(error) => (None, Some(b64std(error.as_bytes()))),
    };
    Inner::HttpResponse {
        id,
        status,
        headers,
        body,
        body_b64,
    }
}
