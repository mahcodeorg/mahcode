//! The one retry policy for model requests, shared by the session runner and
//! the utility calls (see [`crate::utility`]).

use std::time::Duration;

use mahcode_provider::ProviderError;

/// Maximum time to wait for the provider to open a stream or send its next
/// event. A stalled stream becomes a retryable provider error instead of
/// leaving the session in `thinking` forever.
pub const PROVIDER_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// Retries after the first attempt when nothing else is configured.
pub const DEFAULT_MAX_PROVIDER_RETRIES: usize = 10;

/// How often a failed model request is repeated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Retries after the first attempt.
    pub max_retries: usize,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_PROVIDER_RETRIES)
    }
}

/// One retry the policy granted.
#[derive(Debug)]
pub struct Retry {
    /// One-based retry number.
    pub attempt: usize,
    /// Wait before the next request.
    pub delay: Duration,
    /// The failure being retried.
    pub error: ProviderError,
}

impl RetryPolicy {
    pub const fn new(max_retries: usize) -> Self {
        Self { max_retries }
    }

    /// Decide what follows a failure after `retries_done` retries. `Err` is the
    /// error to report: a long quota window, a permanent error, or the last
    /// one once the attempts are used up. Waits are 3, 4, ... seconds.
    pub fn next(&self, retries_done: usize, error: ProviderError) -> Result<Retry, ProviderError> {
        if let Some(error) = crate::quota_window::long_window_error(&error) {
            return Err(error);
        }
        if !is_retryable_provider_error(&error) || retries_done >= self.max_retries {
            return Err(error);
        }
        let attempt = retries_done + 1;
        Ok(Retry {
            attempt,
            delay: Duration::from_secs(attempt as u64 + 2),
            error,
        })
    }
}

/// Which provider errors are worth repeating the request for.
pub fn is_retryable_provider_error(error: &ProviderError) -> bool {
    match error {
        ProviderError::Http(error) => {
            error.is_connect()
                || error.is_timeout()
                || error.is_body()
                || error
                    .status()
                    .is_some_and(|status| status.as_u16() == 429 || status.is_server_error())
        }
        ProviderError::Stream(_) | ProviderError::RateLimit(_) => true,
        ProviderError::ApiError { status, .. } => *status == 429 || (500..600).contains(status),
        ProviderError::Json(_)
        | ProviderError::Authentication(_)
        | ProviderError::InvalidRequest(_)
        | ProviderError::RemoteApi(_)
        | ProviderError::Io(_)
        | ProviderError::Other(_) => false,
    }
}
