//! Request/response types shared by every [`LlmProvider`](crate::traits::LlmProvider)
//! implementation.
//!
//! These types describe a completion request and the incremental stream
//! chunks a provider emits while streaming it. They are provider-agnostic
//! so the rest of the harness (`mahcode-agent`, `mahcode-server`, …) never
//! needs to depend on a vendor-specific SDK.

use serde::{Deserialize, Serialize};

use mahcode_core::{Message, TokenUsage, ToolDefinition};

// ---------------------------------------------------------------------------
// Thinking config
// ---------------------------------------------------------------------------

/// Optional reasoning/budget configuration forwarded to the provider.
///
/// Serializes as `{"budget_tokens": <n>}` when present.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThinkingConfig {
    /// Maximum tokens the model may spend on its internal reasoning trace.
    pub budget_tokens: Option<u32>,
}

// ---------------------------------------------------------------------------
// Completion request
// ---------------------------------------------------------------------------

/// A completion request sent to an [`LlmProvider`].
///
/// Fields mirror the common subset of vendor request schemas (Anthropic,
/// OpenAI, Gemini) so one request type can route to any backend.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompletionRequest {
    /// Model identifier, e.g. `"claude-3-5-sonnet-20241022"`.
    pub model: String,
    /// Conversation history, oldest first.
    pub messages: Vec<Message>,
    /// Tools the model may request calls for.
    pub tools: Vec<ToolDefinition>,
    /// Sampling temperature, when the provider supports it.
    pub temperature: Option<f32>,
    /// Hard cap on completion tokens, when the provider supports it.
    pub max_tokens: Option<u32>,
    /// Thinking/reasoning budget, when the provider supports it.
    pub thinking: Option<ThinkingConfig>,
}

impl CompletionRequest {
    /// Construct a new request for `model` carrying `messages`.
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            messages,
            tools: Vec::new(),
            temperature: None,
            max_tokens: None,
            thinking: None,
        }
    }

    /// Attach `tools` to the request.
    pub fn with_tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.tools = tools;
        self
    }

    /// Set the sampling `temperature`.
    pub fn with_temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature);
        self
    }

    /// Cap the completion at `max_tokens`.
    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// Enable thinking with `config`.
    pub fn with_thinking(mut self, config: ThinkingConfig) -> Self {
        self.thinking = Some(config);
        self
    }
}

// ---------------------------------------------------------------------------
// Stream chunks
// ---------------------------------------------------------------------------

/// A partial tool call reported mid-stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallDelta {
    /// Ordinal position of this tool call within the turn.
    pub index: usize,
    /// Provider-assigned invocation id, when known.
    pub id: Option<String>,
    /// Tool name, when known.
    pub name: Option<String>,
    /// Incremental JSON argument fragment for this call.
    pub arguments_delta: String,
}

/// A single incremental event emitted while streaming a completion.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamChunk {
    /// Reasoning trace fragment (not billable as output on some providers).
    Thinking(String),
    /// Text content fragment.
    Content(String),
    /// Partial tool call fragment.
    ToolCall(ToolCallDelta),
    /// Final token accounting for the completed turn.
    Usage(TokenUsage),
    /// Stream terminated successfully.
    ///
    /// Carries the provider's finish reason when the provider reports one
    /// (e.g. `"stop"`, `"max_tokens"`, `"safety"`); `None` when the provider
    /// does not report a reason.
    Done(Option<String>),
}

impl StreamChunk {
    /// `true` when the chunk signals end of stream.
    pub fn is_done(&self) -> bool {
        matches!(self, StreamChunk::Done(_))
    }
}
