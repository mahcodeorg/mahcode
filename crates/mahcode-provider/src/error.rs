//! Provider-specific error types.
//!
//! Every failure produced by an [`LlmProvider`](crate::traits::LlmProvider)
//! implementation funnels through this enum so callers can distinguish
//! transport errors, JSON decode errors, provider-level API errors, and
//! stream interruptions without string matching on messages.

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

    /// Catch-all for errors that do not fit any of the above.
    #[error("provider error: {0}")]
    Other(String),
}
