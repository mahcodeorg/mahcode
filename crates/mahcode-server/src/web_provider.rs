mod client;
mod installer;
mod normalize;
mod types;

#[cfg(test)]
mod installer_tests;
#[cfg(test)]
mod normalize_tests;
#[cfg(test)]
mod types_tests;

use std::path::Path;
use std::sync::Arc;

use client::DonsetchClient;
use tokio::sync::Mutex;

pub use types::{
    CrawlRequest, CrawlResponse, FetchRequest, FetchResponse, ProviderStatus, ScreenshotRequest,
    ScreenshotResponse, SearchRequest, SearchResponse,
};

struct SharedState {
    status: ProviderStatus,
    client: Option<DonsetchClient>,
}

/// Cloneable handle to the private, managed DonSeTch-backed web provider.
///
/// `start_background` returns immediately. Installation and MCP initialization
/// happen off the daemon startup path; calls made before readiness fail with
/// the current provider status.
#[derive(Clone)]
pub struct WebProvider {
    state: Arc<Mutex<SharedState>>,
    operations: Arc<Mutex<()>>,
}

impl WebProvider {
    /// Construct an inert handle for tests and explicitly disabled deployments.
    pub fn disabled(reason: impl Into<String>) -> Self {
        Self {
            state: Arc::new(Mutex::new(SharedState {
                status: ProviderStatus::Unavailable {
                    reason: reason.into(),
                },
                client: None,
            })),
            operations: Arc::new(Mutex::new(())),
        }
    }

    #[cfg(test)]
    pub fn unavailable_for_tests() -> Self {
        Self::disabled("disabled in test")
    }

    pub fn start_background(data_dir: impl AsRef<Path>) -> Self {
        let state = Arc::new(Mutex::new(SharedState {
            status: ProviderStatus::Installing,
            client: None,
        }));
        let task_state = Arc::clone(&state);
        let data_dir = data_dir.as_ref().to_path_buf();
        tokio::spawn(async move {
            let result = async {
                let binary = installer::ensure_installed(&data_dir).await?;
                DonsetchClient::start(&binary).await
            }
            .await;
            let mut shared = task_state.lock().await;
            match result {
                Ok(client) => {
                    shared.status = ProviderStatus::Ready {
                        version: installer::VERSION.into(),
                    };
                    shared.client = Some(client);
                }
                Err(error) => {
                    shared.status = ProviderStatus::Unavailable { reason: error };
                    shared.client = None;
                }
            }
        });
        Self {
            state,
            operations: Arc::new(Mutex::new(())),
        }
    }

    pub async fn status(&self) -> ProviderStatus {
        self.state.lock().await.status.clone()
    }

    pub async fn search(
        &self,
        request: SearchRequest,
    ) -> Result<SearchResponse, ProviderUnavailable> {
        self.call("web_search", request.into_arguments(), 60)
            .await
            .and_then(normalize::search)
    }

    pub async fn fetch(&self, request: FetchRequest) -> Result<FetchResponse, ProviderUnavailable> {
        self.call("web_fetch", request.into_arguments(), 120)
            .await
            .and_then(normalize::fetch)
    }

    pub async fn crawl(&self, request: CrawlRequest) -> Result<CrawlResponse, ProviderUnavailable> {
        self.call("web_crawl", request.into_arguments(), 600)
            .await
            .and_then(normalize::crawl)
    }

    pub async fn screenshot(
        &self,
        request: ScreenshotRequest,
    ) -> Result<ScreenshotResponse, ProviderUnavailable> {
        self.call("web_screenshot", request.into_arguments(), 120)
            .await
            .and_then(normalize::screenshot)
    }

    async fn call(
        &self,
        name: &'static str,
        args: serde_json::Value,
        seconds: u64,
    ) -> Result<serde_json::Value, ProviderUnavailable> {
        // Run the exchange in a detached task so cancelling a caller cannot
        // drop a half-read JSON-RPC response and leave this stream reusable.
        let state = Arc::clone(&self.state);
        let operations = Arc::clone(&self.operations);
        tokio::spawn(async move {
            let _operation = operations.lock().await;
            let mut client = {
                let mut shared = state.lock().await;
                let Some(client) = shared.client.take() else {
                    return Err(ProviderUnavailable(shared.status.to_string()));
                };
                client
            };
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(seconds),
                client.call(name, args, seconds),
            )
            .await;
            match result {
                Ok(Ok(value)) => {
                    state.lock().await.client = Some(client);
                    Ok(value)
                }
                Ok(Err(error)) if !error.retire_connection => {
                    state.lock().await.client = Some(client);
                    Err(ProviderUnavailable(error.message))
                }
                Ok(Err(error)) => {
                    let mut shared = state.lock().await;
                    shared.status = ProviderStatus::Unavailable {
                        reason: "DonSeTch connection failed; restart the daemon to retry".into(),
                    };
                    Err(ProviderUnavailable(error.message))
                }
                Err(_) => {
                    let mut shared = state.lock().await;
                    shared.status = ProviderStatus::Unavailable {
                        reason: "DonSeTch operation timed out; connection was retired".into(),
                    };
                    Err(ProviderUnavailable(format!(
                        "{name} timed out after {seconds} seconds"
                    )))
                }
            }
        })
        .await
        .map_err(|_| ProviderUnavailable("DonSeTch operation task failed".into()))?
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("web provider unavailable: {0}")]
pub struct ProviderUnavailable(pub String);
