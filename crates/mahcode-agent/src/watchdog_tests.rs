use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

use async_trait::async_trait;
use mahcode_core::{SessionId, tool::ToolRegistry};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError};

use crate::{CancellationToken, WatchdogEvaluationRequest, WatchdogEvaluator, WatchdogMode, WatchdogSettings};

struct StalledProvider(AtomicBool);

#[async_trait]
impl LlmProvider for StalledProvider {
    fn provider_name(&self) -> &'static str { "watchdog-stalled-test" }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.0.store(true, Ordering::SeqCst);
        std::future::pending().await
    }
}

#[tokio::test]
async fn cancellation_aborts_stalled_provider_stream_creation() {
    let provider = Arc::new(StalledProvider(AtomicBool::new(false)));
    let evaluator = WatchdogEvaluator::new(provider.clone(), ToolRegistry::new(), "/tmp");
    let cancellation = CancellationToken::new();
    let task_token = cancellation.clone();
    let task = tokio::spawn(async move {
        let session_id = SessionId::new();
        evaluator.evaluate(WatchdogEvaluationRequest {
            session_id,
            model: "test-model",
            settings: &WatchdogSettings::default(),
            mode: WatchdogMode::ReactingToStop,
            activity: "root idle",
            transcript_snapshot: mahcode_core::Message::user(session_id, "recent transcript"),
            cancel_token: task_token,
            on_thinking: None,
        }).await
    });
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while !provider.0.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    }).await.expect("provider stream creation started");
    cancellation.cancel();
    let result = tokio::time::timeout(std::time::Duration::from_secs(1), task)
        .await.expect("cancelled evaluation returns promptly").unwrap();
    assert!(matches!(result, Err(crate::AgentError::Cancelled)));
}
