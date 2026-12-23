//! Provider-specific error types.
//!
//! Every failure produced by an [`LlmProvider`](crate::traits::LlmProvider)
//! implementation funnels through this enum so callers can distinguish
//! transport errors, JSON decode errors, provider-level API errors, and
//! stream interruptions without string matching on messages.

use reqwest::StatusCode;
use thiserror::Error;

/// All errors raised by the provider layer.
#[derive(Error, Debug)]
pub enum ProviderError {
    /// Underlying HTTP transport failure (reqwest).
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    /// JSON (de)serialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Byte-level stream interruption or framing failure.
    #[error("stream error: {0}")]
    Stream(String),

    /// 401 / missing or invalid credentials.
    #[error("authentication error: {0}")]
    Authentication(String),

    /// 429 rate-limit response.
    #[error("rate limit exceeded: {0}")]
    RateLimit(String),

    /// Non-success provider API response carrying the HTTP status and body.
    #[error("API error (status {status}): {message}")]
    ApiError {
        status: u16,
        message: String,
    },

    /// Malformed or otherwise invalid client-side request.
    #[error("invalid request: {0}")]
    InvalidRequest(String),

    /// Remote API or external process execution failure.
    #[error("remote API error: {0}")]
    RemoteApi(String),

    /// Underlying I/O error.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Catch-all for errors that do not fit any of the above.
    #[error("provider error: {0}")]
    Other(String),
}

// ---------------------------------------------------------------------------
// Error response parsing
// ---------------------------------------------------------------------------

/// Parse a non-success provider error response into a [`ProviderError`].
///
/// Extracts the human-readable message from the JSON body (`.error.message`)
/// when present, falling back to the raw body text, then maps the HTTP status
/// to the appropriate error variant: 401 → [`Authentication`](ProviderError::Authentication),
/// 429 → [`RateLimit`](ProviderError::RateLimit), anything else →
/// [`ApiError`](ProviderError::ApiError).
pub(crate) fn parse_error_response(status: StatusCode, bytes: &[u8]) -> ProviderError {
    let message = extract_error_message_from_bytes(bytes);
    match status.as_u16() {
        401 => ProviderError::Authentication(message),
        429 => ProviderError::RateLimit(message),
        code => ProviderError::ApiError {
            status: code,
            message,
        },
    }
}

/// Extract the human-readable message from a provider error response body.
///
/// Parses the body as JSON and reads `.error.message` when available;
/// otherwise falls back to the raw body as a lossy UTF-8 string.
fn extract_error_message_from_bytes(bytes: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) {
        if let Some(msg) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return msg.to_string();
        }
    }
    String::from_utf8_lossy(bytes).to_string()
}

/// Classify an error object that arrived inside a successful (HTTP 200) event
/// stream, as OpenAI-compatible proxies and Messages / Responses APIs send it.
///
/// Permanent failures (credentials, malformed request) stay permanent; rate
/// limits, overload, upstream and unrecognized failures are temporary.
pub(crate) fn stream_error(error: &serde_json::Value) -> ProviderError {
    let text = |key: &str| {
        error
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    };
    let message = match error.get("message").and_then(serde_json::Value::as_str) {
        Some(message) => message.to_string(),
        None => error
            .as_str()
            .map_or_else(|| error.to_string(), str::to_string),
    };
    let status = ["code", "status"].iter().find_map(|key| {
        let value = error.get(*key)?;
        let number = value
            .as_u64()
            .or_else(|| value.as_str().and_then(|s| s.parse().ok()))?;
        u16::try_from(number).ok().filter(|n| (400..600).contains(n))
    });
    let kind = format!("{} {} {}", text("type"), text("code"), text("status")).to_ascii_lowercase();
    let is = |markers: &[&str]| markers.iter().any(|marker| kind.contains(marker));
    match status {
        Some(401) => ProviderError::Authentication(message),
        Some(429) => ProviderError::RateLimit(message),
        Some(408) => ProviderError::Stream(message),
        Some(status) => ProviderError::ApiError { status, message },
        None if is(&["authentication", "invalid_api_key", "unauthenticated"]) => {
            ProviderError::Authentication(message)
        }
        None if is(&["insufficient_quota", "billing", "credit"]) => ProviderError::ApiError {
            status: 402,
            message,
        },
        None if is(&["permission"]) => ProviderError::ApiError {
            status: 403,
            message,
        },
        None if is(&["rate_limit", "resource_exhausted"]) => ProviderError::RateLimit(message),
        None if is(&[
            "invalid_request",
            "invalid_argument",
            "invalid_prompt",
            "context_length",
            "not_found",
            "request_too_large",
            "content_policy",
        ]) =>
        {
            ProviderError::InvalidRequest(message)
        }
        None => ProviderError::Stream(message),
    }
}
