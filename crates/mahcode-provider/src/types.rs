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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThinkingConfig {
    /// Maximum tokens the model may spend on its internal reasoning trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<u32>,
    /// Reasoning effort level (e.g. `"low"`, `"medium"`, `"high"`, `"xhigh"`, `"max"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl ThinkingConfig {
    /// Thinking config with a specific token budget.
    pub fn for_budget(budget_tokens: u32) -> Self {
        Self {
            budget_tokens: Some(budget_tokens),
            effort: None,
        }
    }

    /// Thinking config with a named reasoning effort level.
    pub fn for_effort(effort: impl Into<String>) -> Self {
        Self {
            budget_tokens: None,
            effort: Some(effort.into()),
        }
    }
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
    /// Optional mahcode inference session identity (`ses_` plus 26 characters).
    ///
    /// When the provider config declares session-id headers, it is sent in
    /// them to preserve inference session affinity; the OpenCode-compatible
    /// config consumes it via the `x-opencode-session` header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inference_session_id: Option<String>,
    /// Whether the target model accepts image input. When `false`, providers
    /// send no image bytes and replace tool-result images with a text note
    /// (see [`crate::image_policy::text_only_messages`]).
    #[serde(default = "default_supports_images")]
    pub supports_images: bool,
    /// Files named in message text that are sent with it.
    #[serde(skip)]
    pub text_files: crate::TextFiles,
}

fn default_supports_images() -> bool {
    true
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
            inference_session_id: None,
            supports_images: true,
            text_files: crate::TextFiles::None,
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

    /// Attach the inference session ID to the request.
    pub fn with_inference_session_id(mut self, id: impl Into<String>) -> Self {
        self.inference_session_id = Some(id.into());
        self
    }
}

// ---------------------------------------------------------------------------
// Stream chunks
// ---------------------------------------------------------------------------

impl ToolCallDelta {
    /// `index` of a fragment whose gateway did not number it.
    pub const UNNUMBERED: usize = usize::MAX;
}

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

/// Whether a [`StreamChunk::Done`] reason means the output was cut at the
/// length limit (Anthropic `max_tokens`, OpenAI `length`, Gemini `MAX_TOKENS`).
pub fn is_length_limit_reason(reason: &str) -> bool {
    reason.eq_ignore_ascii_case("max_tokens") || reason.eq_ignore_ascii_case("length")
}

impl StreamChunk {
    /// `true` when this reports output cut at the length limit.
    pub fn is_truncation(&self) -> bool {
        matches!(self, StreamChunk::Done(Some(reason)) if is_length_limit_reason(reason))
    }

    /// `true` when the chunk signals end of stream.
    pub fn is_done(&self) -> bool {
        matches!(self, StreamChunk::Done(_))
    }
}
