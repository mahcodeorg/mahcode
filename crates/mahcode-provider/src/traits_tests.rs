//! Unit tests for the `LlmProvider` trait and mock implementations.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `traits.rs`.

use async_trait::async_trait;
use futures_util::StreamExt;

use super::*;

// ---------------------------------------------------------------------------
// Mock provider
// ---------------------------------------------------------------------------

/// Returns a fixed sequence of chunks, ignoring the request.
struct MockProvider;

#[async_trait]
impl LlmProvider for MockProvider {
    fn provider_name(&self) -> &'static str {
        "mock"
    }

    async fn stream(
        &self,
        _req: &CompletionRequest,
    ) -> Result<BoxStreamChunk, ProviderError> {
        let chunks = vec![
            Ok(StreamChunk::Thinking("pondering".to_string())),
            Ok(StreamChunk::Content("hello ".to_string())),
            Ok(StreamChunk::Content("world".to_string())),
            Ok(StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_1".to_string()),
                name: Some("grep".to_string()),
                arguments_delta: "{\"query\":".to_string(),
            })),
            Ok(StreamChunk::Usage(mahcode_core::TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 12,
                output_tokens: 7,
                reasoning_tokens: 3,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                ..Default::default()
            })),
            Ok(StreamChunk::Done(None)),
        ];
        Ok(Box::pin(futures_util::stream::iter(chunks)))
    }
}

/// Immediately fails with an authentication error.
struct FailingProvider;

#[async_trait]
impl LlmProvider for FailingProvider {
    fn provider_name(&self) -> &'static str {
        "failing"
    }

    async fn stream(
        &self,
        _req: &CompletionRequest,
    ) -> Result<BoxStreamChunk, ProviderError> {
        Err(ProviderError::Authentication("bad api key".to_string()))
    }
}

// ---------------------------------------------------------------------------
// Trait contract tests
// ---------------------------------------------------------------------------

#[test]
fn mock_provider_name() {
    let provider = MockProvider;
    assert_eq!(provider.provider_name(), "mock");
}

#[tokio::test]
async fn mock_stream_emits_expected_chunk_sequence() {
    let provider = MockProvider;
    let req = CompletionRequest::new("mock-model", Vec::new());

    let mut stream = provider.stream(&req).await.expect("stream must start");
    let mut collected = Vec::new();
    while let Some(chunk) = stream.next().await {
        collected.push(chunk.expect("chunk must not be an error"));
    }

    assert_eq!(
        collected,
        vec![
            StreamChunk::Thinking("pondering".to_string()),
            StreamChunk::Content("hello ".to_string()),
            StreamChunk::Content("world".to_string()),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_1".to_string()),
                name: Some("grep".to_string()),
                arguments_delta: "{\"query\":".to_string(),
            }),
            StreamChunk::Usage(mahcode_core::TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 12,
                output_tokens: 7,
                reasoning_tokens: 3,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                ..Default::default()
            }),
            StreamChunk::Done(None),
        ]
    );
    assert!(collected.last().unwrap().is_done());
}

#[tokio::test]
async fn failing_provider_returns_auth_error() {
    let provider = FailingProvider;
    let req = CompletionRequest::new("model", Vec::new());

    let result = provider.stream(&req).await;
    assert!(matches!(result, Err(ProviderError::Authentication(_))));
}

#[tokio::test]
async fn provider_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MockProvider>();
}
