//! A locked bot's model gets no file from outside by having its path written.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, TextFiles,
};

use crate::dispatch::resolve_provider_for_model;
use crate::routes::AppState;

struct Confined {
    inner: Arc<dyn LlmProvider>,
    roots: Arc<[PathBuf]>,
}

#[async_trait]
impl LlmProvider for Confined {
    fn provider_name(&self) -> &'static str {
        self.inner.provider_name()
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let mut req = req.clone();
        req.text_files = TextFiles::Within(Arc::clone(&self.roots));
        self.inner.stream(&req).await
    }
}

/// The provider for `model_id`, held to `roots` when the turn is locked.
pub(crate) fn provider_for(
    state: &AppState,
    model_id: &str,
    roots: Option<&Arc<[PathBuf]>>,
) -> Arc<dyn LlmProvider> {
    let provider = resolve_provider_for_model(state, model_id);
    match roots {
        Some(roots) => Arc::new(Confined { inner: provider, roots: Arc::clone(roots) }),
        None => provider,
    }
}
