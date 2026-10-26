//! Core provider trait.
//!
//! [`LlmProvider`] is the abstraction every vendor backend (Anthropic,
//! OpenAI, Gemini, …) implements. Providers turn a [`CompletionRequest`]
//! into a stream of [`StreamChunk`](crate::types::StreamChunk) events.

use async_trait::async_trait;
use futures_util::Stream;
use std::pin::Pin;

use crate::error::ProviderError;
use crate::types::{CompletionRequest, StreamChunk};

/// Boxed, `Send` stream of stream chunks returned by [`LlmProvider::stream`].
pub type BoxStreamChunk =
    Pin<Box<dyn Stream<Item = Result<StreamChunk, ProviderError>> + Send>>;

/// Unified LLM client interface implemented by every provider backend.
///
/// Implementors must be `Send + Sync` so they can be shared across agent
/// steps and stored behind `Arc<dyn LlmProvider>` in the session runner.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Human-readable provider name, e.g. `"anthropic"`, `"openai"`.
    fn provider_name(&self) -> &'static str;

    /// Stream `req` as a sequence of [`StreamChunk`]s.
    ///
    /// Returns an error for transport failures, authentication problems,
    /// rate limits, or malformed requests. A successful stream ends with a
    /// [`StreamChunk::Done`] chunk.
    async fn stream(
        &self,
        req: &CompletionRequest,
    ) -> Result<BoxStreamChunk, ProviderError>;
}
