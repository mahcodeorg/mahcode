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
pub mod chatgpt;
pub mod chatgpt_auth;
pub mod error;
pub mod gemini;
pub mod image_policy;
pub mod model_catalog;
pub mod model_registry;
pub mod openai;
pub mod text_files;
pub mod traits;
pub mod types;
pub mod vision;

pub use accumulator::StreamAccumulator;
pub use anthropic::{AnthropicConfig, AnthropicProvider};
pub use chatgpt::ChatGptProvider;
pub use error::ProviderError;
pub use gemini::{GeminiConfig, GeminiProvider};
pub use model_catalog::{
    DiscoveredModel, context_window_for_model, discover_gateway_provider_models,
    friendly_name_for_model,
};
pub use model_registry::{ModelMetadata, lookup_model_metadata};
pub use openai::{OpenAiConfig, OpenAiProvider};
pub use text_files::TextFiles;
pub use traits::{BoxStreamChunk, LlmProvider};
pub use types::{CompletionRequest, StreamChunk, ThinkingConfig, ToolCallDelta};
pub use vision::{default_vision_for_model, resolve_vision};

#[cfg(test)]
mod accumulator_tests;
#[cfg(test)]
mod anthropic_tests;
#[cfg(test)]
mod gemini_tests;
#[cfg(test)]
mod image_policy_tests;
#[cfg(test)]
mod openai_tests;
#[cfg(test)]
mod tool_images_tests;
#[cfg(test)]
mod traits_tests;
#[cfg(test)]
mod types_tests;
#[cfg(test)]
mod vision_tests;
#[cfg(test)]
mod stream_error_tests;
#[cfg(test)]
mod text_files_tests;
