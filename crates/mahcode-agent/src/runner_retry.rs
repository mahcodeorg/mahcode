//! Which provider errors the runner retries with backoff.

use mahcode_provider::ProviderError;

pub(crate) fn is_retryable_provider_error(error: &ProviderError) -> bool {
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
