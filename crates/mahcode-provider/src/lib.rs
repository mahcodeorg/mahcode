//! # `mahcode-provider`
//!
//! Unified LLM client layer for the `mahcode` agent harness.
//!
//! This crate defines the provider-agnostic contracts that every vendor
//! backend (Anthropic, OpenAI, Gemini, …) implements:
//!
//! - [`error::ProviderError`] — unified error type
//! - [`types::CompletionRequest`] — provider-agnostic completion request
//! - [`types::StreamChunk`] — incremental stream events
//! - [`traits::LlmProvider`] — the trait every backend implements
//!
//! Concrete vendor clients live behind this trait and are wired up in
//! later Phase 3 units.

pub mod accumulator;
pub mod anthropic;
pub mod antigravity;
pub mod chatgpt;
pub mod chatgpt_auth;
pub mod cli_stream_provider;
pub mod error;
pub mod gemini;
pub mod model_catalog;
pub mod openai;
pub mod opencode_free;
pub mod traits;
pub mod types;

pub use accumulator::StreamAccumulator;
pub use anthropic::{AnthropicConfig, AnthropicProvider};
pub use antigravity::{
    AntigravityAdapter, AntigravityProvider, KNOWN_ANTIGRAVITY_MODELS,
    discover_antigravity_models,
};
pub use chatgpt::ChatGptProvider;
pub use cli_stream_provider::{CliStreamAdapter, CliStreamProvider};
pub use error::ProviderError;
pub use gemini::{GeminiConfig, GeminiProvider};
pub use model_catalog::DiscoveredModel;
pub use openai::{OpenAiConfig, OpenAiProvider};
pub use opencode_free::{
    KNOWN_OPENCODE_FREE_MODELS, OpencodeFreeAdapter, OpencodeFreeProvider,
    discover_opencode_free_models, resolve_opencode_binary,
};
pub use traits::{BoxStreamChunk, LlmProvider};
pub use types::{CompletionRequest, StreamChunk, ThinkingConfig, ToolCallDelta};

#[cfg(test)]
mod accumulator_tests;
#[cfg(test)]
mod anthropic_tests;
#[cfg(test)]
mod antigravity_tests;
#[cfg(test)]
mod cli_stream_provider_tests;
#[cfg(test)]
mod gemini_tests;
#[cfg(test)]
mod openai_tests;
#[cfg(test)]
mod opencode_free_tests;
#[cfg(test)]
mod traits_tests;
#[cfg(test)]
mod types_tests;
