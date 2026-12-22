//! Anthropic Messages API provider.
//!
//! Implements [`LlmProvider`] over Anthropic's `/v1/messages` streaming
//! endpoint (`text/event-stream`).
//!
//! SSE parsing lives in [`parse_anthropic_sse`], a pure function so it can
//! be unit-tested deterministically without any network.

use async_trait::async_trait;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::error::ProviderError;
use crate::traits::{BoxStreamChunk, LlmProvider};
use crate::types::{CompletionRequest, StreamChunk, ToolCallDelta};
use mahcode_core::{Message, Role, TokenUsage};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Default Anthropic API base URL.
const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

/// Default Anthropic API version header value.
const DEFAULT_ANTHROPIC_VERSION: &str = "2023-06-01";

/// Messages API path, appended to the configured base URL.
const API_PATH: &str = "/v1/messages";

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Configuration for an Anthropic provider.
#[derive(Clone, Debug)]
pub struct AnthropicConfig {
    /// API key used for `x-api-key` bearer authentication.
    pub api_key: String,
    /// Base URL of the API, e.g. `https://api.anthropic.com`.
    pub base_url: String,
    /// Value of the `anthropic-version` header.
    pub anthropic_version: String,
    /// Optional value of the `anthropic-beta` header.
    pub anthropic_beta: Option<String>,
}

impl AnthropicConfig {
    /// Create a new config pointing at Anthropic's public API.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            anthropic_version: DEFAULT_ANTHROPIC_VERSION.to_string(),
            anthropic_beta: None,
        }
    }

    /// Override the base URL.
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Set the `anthropic-beta` header value, e.g. `"prompt-caching-2024-07-31"`.
    pub fn with_beta(mut self, beta: impl Into<String>) -> Self {
        self.anthropic_beta = Some(beta.into());
        self
    }
}

// ---------------------------------------------------------------------------
// Provider
// ---------------------------------------------------------------------------

/// Anthropic Messages API client.
pub struct AnthropicProvider {
    config: AnthropicConfig,
    client: reqwest::Client,
}

impl AnthropicProvider {
    /// Create a provider with a default [`reqwest::Client`].
    pub fn new(config: AnthropicConfig) -> Self {
        let client = reqwest::Client::new();
        Self { config, client }
    }

    /// Create a provider with a custom [`reqwest::Client`] (useful for tests).
    pub fn with_client(config: AnthropicConfig, client: reqwest::Client) -> Self {
        Self { config, client }
    }

    /// URL of the `/v1/messages` endpoint.
    fn messages_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        format!("{base}{API_PATH}")
    }

    /// Headers sent with every Anthropic request.
    ///
    /// `x-api-key` carries the credential, `anthropic-version` pins the API
    /// revision, and `anthropic-beta` is only sent when configured.
    pub(crate) fn request_headers(&self) -> Vec<(&'static str, String)> {
        let mut headers = vec![
            ("x-api-key", self.config.api_key.clone()),
            ("anthropic-version", self.config.anthropic_version.clone()),
            ("content-type", "application/json".to_string()),
        ];
        if let Some(beta) = &self.config.anthropic_beta {
            headers.push(("anthropic-beta", beta.clone()));
        }
        headers
    }

    /// Build the Anthropic messages request body from a [`CompletionRequest`].
    pub(crate) fn build_request_body(&self, req: &CompletionRequest) -> serde_json::Value {
        // Thinking mode requires max_tokens to be present and larger than the
        // budget; default to budget + 4096 when max_tokens is unset.
        let budget = req
            .thinking
            .as_ref()
            .and_then(|config| config.budget_tokens);
        let max_tokens = match (req.max_tokens, budget) {
            (Some(mt), Some(budget)) if mt > budget => Some(mt),
            (_, Some(budget)) => Some(budget + 4096),
            (Some(mt), None) => Some(mt),
            (None, None) => None,
        };

        let thinking = budget.map(|budget| ThinkingBlock {
            r#type: "enabled".to_string(),
            budget_tokens: budget,
        });

        // System messages are lifted into a top-level `system` string.
        let system_text: String = req
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str())
            .collect::<Vec<&str>>()
            .join("\n\n");
        let system = (!system_text.is_empty()).then_some(system_text);

        let source = crate::image_policy::request_messages(req);
        let with_images = crate::image_policy::image_message_indices(&source);
        let messages: Vec<AnthropicMessage> = source
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role != Role::System)
            .map(|(index, m)| AnthropicMessage::from_core(m, with_images.contains(&index)))
            .collect();

        let tools = (!req.tools.is_empty()).then(|| {
            req.tools
                .iter()
                .map(|t| AnthropicTool {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    input_schema: t.parameters.clone(),
                })
                .collect::<Vec<_>>()
        });

        serde_json::to_value(MessagesRequest {
            model: req.model.clone(),
            max_tokens,
            system,
            messages,
            tools,
            stream: true,
            thinking,
        })
        .expect("Anthropic request body is always serializable")
    }

    /// Map a non-success HTTP response to a [`ProviderError`].
    pub(crate) fn handle_error_response(&self, status: StatusCode, body: &str) -> ProviderError {
        crate::error::parse_error_response(status, body.as_bytes())
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn provider_name(&self) -> &'static str {
        "anthropic"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let url = self.messages_url();
        let body = self.build_request_body(req);
        debug!(
            target: "mahcode-provider::anthropic",
            url = %url,
            body = %body,
            "sending messages request"
        );

        let mut request = self.client.post(&url);
        for (name, value) in &self.request_headers() {
            request = request.header(*name, value.clone());
        }
        let request = request.json(&body);

        let response = request.send().await.map_err(ProviderError::Http)?;
        let status = response.status();

        if !status.is_success() {
            let body_text = response.text().await.unwrap_or_default();
            warn!(
                target: "mahcode-provider::anthropic",
                status = %status,
                body = %body_text,
                "messages request failed"
            );
            return Err(self.handle_error_response(status, &body_text));
        }

        let byte_stream = response.bytes_stream();
        let event_stream = byte_stream.eventsource();

        let chunk_stream = event_stream
            .map(|event_result| match event_result {
                Ok(event) => {
                    let event_type = event.event.as_str();
                    match parse_anthropic_sse(event_type, &event.data) {
                        Ok(chunks) => chunks.into_iter().map(Ok).collect::<Vec<_>>(),
                        Err(e) => vec![Err(e)],
                    }
                }
                Err(e) => vec![Err(ProviderError::Stream(e.to_string()))],
            })
            .flat_map(futures_util::stream::iter)
            .boxed();

        Ok(chunk_stream)
    }
}

// ---------------------------------------------------------------------------
// Request serialization
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct MessagesRequest {
    model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<AnthropicTool>>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<ThinkingBlock>,
}

/// Tool as advertised to Anthropic: `name`, `description`, `input_schema`.
#[derive(Serialize)]
struct AnthropicTool {
    name: String,
    description: String,
    input_schema: serde_json::Value,
}

/// Thinking block: `{"type": "enabled", "budget_tokens": N}`.
#[derive(Serialize)]
struct ThinkingBlock {
    #[serde(rename = "type")]
    r#type: String,
    budget_tokens: u32,
}

/// A single message in the Anthropic `messages` array.
#[derive(Serialize)]
struct AnthropicMessage {
    role: String,
    content: AnthropicContent,
}

/// Content is either a plain string or an array of content blocks.
#[derive(Serialize)]
#[serde(untagged)]
enum AnthropicContent {
    Blocks(Vec<ContentBlock>),
    String(String),
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum ContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "tool_use")]
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    #[serde(rename = "tool_result")]
    ToolResult {
        tool_use_id: String,
        content: ToolResultContent,
        #[serde(skip_serializing_if = "is_false")]
        is_error: bool,
    },
}

/// `tool_result.content`: a plain string, or text + image blocks when the
/// tool returned images (e.g. a browser screenshot).
#[derive(Serialize)]
#[serde(untagged)]
enum ToolResultContent {
    Text(String),
    Blocks(Vec<ToolResultBlock>),
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum ToolResultBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { source: ImageSource },
}

#[derive(Serialize)]
struct ImageSource {
    #[serde(rename = "type")]
    kind: &'static str,
    media_type: String,
    data: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl AnthropicMessage {
    /// Convert a core [`Message`] into an Anthropic message.
    fn from_core(message: &Message, include_images: bool) -> Self {
        let role = match message.role {
            Role::User | Role::Tool => "user",
            Role::Assistant => "assistant",
            Role::System => "system", // filtered out by callers
        };

        let content = match message.role {
            Role::Tool => AnthropicContent::Blocks(tool_result_blocks(message, include_images)),
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !message.content.is_empty() {
                    blocks.push(ContentBlock::Text {
                        text: message.content.clone(),
                    });
                }
                for tool_call in &message.tool_calls {
                    blocks.push(ContentBlock::ToolUse {
                        id: tool_call.id.clone(),
                        name: tool_call.name.clone(),
                        input: tool_call.arguments.clone(),
                    });
                }
                AnthropicContent::Blocks(blocks)
            }
            _ => AnthropicContent::String(message.content.clone()),
        };

        Self {
            role: role.to_string(),
            content,
        }
    }
}

/// Turn a tool [`Message`] into content blocks: text (if any) plus one
/// `tool_result` block per recorded result.
fn tool_result_blocks(message: &Message, include_images: bool) -> Vec<ContentBlock> {
    let mut blocks = Vec::new();
    if !message.content.is_empty() {
        blocks.push(ContentBlock::Text {
            text: message.content.clone(),
        });
    }
    for result in &message.tool_results {
        let content = if result.images.is_empty() || !include_images {
            ToolResultContent::Text(result.output.clone())
        } else {
            let mut parts = Vec::with_capacity(result.images.len() + 1);
            if !result.output.is_empty() {
                parts.push(ToolResultBlock::Text {
                    text: result.output.clone(),
                });
            }
            parts.extend(result.images.iter().map(|image| ToolResultBlock::Image {
                source: ImageSource {
                    kind: "base64",
                    media_type: image.media_type.clone(),
                    data: image.data.clone(),
                },
            }));
            ToolResultContent::Blocks(parts)
        };
        blocks.push(ContentBlock::ToolResult {
            tool_use_id: result.call_id.clone(),
            content,
            is_error: result.is_error,
        });
    }
    blocks
}

// ---------------------------------------------------------------------------
// Response (SSE) parsing
// ---------------------------------------------------------------------------

/// Parse a single Anthropic SSE event into zero or more stream chunks.
///
/// Anthropic frames look like:
///
/// ```text
/// event: content_block_delta
/// data: {"type": "content_block_delta", "index": 0, "delta": {...}}
/// ```
///
/// This is a pure function so it can be unit-tested without any network.
pub fn parse_anthropic_sse(
    event_type: &str,
    data: &str,
) -> Result<Vec<StreamChunk>, ProviderError> {
    let data = data.trim();
    if data.is_empty() {
        return Ok(Vec::new());
    }

    match event_type {
        "message_start" => parse_message_start(data),
        "content_block_start" => parse_content_block_start(data),
        "content_block_delta" => parse_content_block_delta(data),
        "message_delta" => parse_message_delta(data),
        "message_stop" => Ok(vec![StreamChunk::Done(None)]),
        "error" => parse_error(data),
        // Unknown events (e.g. `ping`) are silently ignored.
        _ => Ok(Vec::new()),
    }
}

fn parse_message_start(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    #[derive(Deserialize)]
    struct Payload {
        message: Option<Message>,
        usage: Option<Usage>,
    }
    #[derive(Deserialize)]
    struct Message {
        usage: Option<Usage>,
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Usage {
        input_tokens: u64,
        cache_creation_input_tokens: u64,
        cache_read_input_tokens: u64,
    }

    let payload: Payload = serde_json::from_str(data).map_err(ProviderError::Json)?;
    let usage = payload
        .message
        .and_then(|message| message.usage)
        .or(payload.usage);
    Ok(usage
        .map(|usage| {
            StreamChunk::Usage(TokenUsage {
                input_tokens: usage
                    .input_tokens
                    .saturating_add(usage.cache_creation_input_tokens)
                    .saturating_add(usage.cache_read_input_tokens),
                cache_read_tokens: usage.cache_read_input_tokens,
                cache_write_tokens: usage.cache_creation_input_tokens,
                ..Default::default()
            })
        })
        .into_iter()
        .collect())
}

fn parse_content_block_start(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    #[derive(Deserialize)]
    struct Payload {
        index: usize,
        content_block: serde_json::Value,
    }

    let payload: Payload = serde_json::from_str(data).map_err(ProviderError::Json)?;
    if payload.content_block.get("type").and_then(|t| t.as_str()) != Some("tool_use") {
        return Ok(Vec::new());
    }

    Ok(vec![StreamChunk::ToolCall(ToolCallDelta {
        index: payload.index,
        id: payload
            .content_block
            .get("id")
            .and_then(|v| v.as_str())
            .map(String::from),
        name: payload
            .content_block
            .get("name")
            .and_then(|v| v.as_str())
            .map(String::from),
        arguments_delta: String::new(),
    })])
}

fn parse_content_block_delta(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    #[derive(Deserialize)]
    struct Payload {
        index: usize,
        delta: serde_json::Value,
    }

    let payload: Payload = serde_json::from_str(data).map_err(ProviderError::Json)?;
    let delta_type = payload
        .delta
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("");

    let text = |value: &serde_json::Value| value.as_str().unwrap_or("").to_string();

    match delta_type {
        "thinking_delta" => Ok(vec![StreamChunk::Thinking(text(
            &payload.delta["thinking"],
        ))]),
        "text_delta" => Ok(vec![StreamChunk::Content(text(&payload.delta["text"]))]),
        "input_json_delta" => Ok(vec![StreamChunk::ToolCall(ToolCallDelta {
            index: payload.index,
            id: None,
            name: None,
            arguments_delta: text(&payload.delta["partial_json"]),
        })]),
        _ => Ok(Vec::new()),
    }
}

fn parse_message_delta(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    #[derive(Deserialize)]
    struct Payload {
        usage: Option<Usage>,
        delta: Option<Delta>,
    }
    #[derive(Deserialize)]
    struct Usage {
        output_tokens: u64,
    }
    #[derive(Deserialize)]
    struct Delta {
        stop_reason: Option<String>,
    }

    let payload: Payload = serde_json::from_str(data).map_err(ProviderError::Json)?;
    let mut chunks: Vec<StreamChunk> = payload
        .usage
        .map(|u| {
            StreamChunk::Usage(TokenUsage {
                output_tokens: u.output_tokens,
                ..Default::default()
            })
        })
        .into_iter()
        .collect();
    // Only a length stop is reported early; `message_stop` ends every stream.
    if let Some(reason) = payload.delta.and_then(|d| d.stop_reason)
        && crate::types::is_length_limit_reason(&reason)
    {
        chunks.push(StreamChunk::Done(Some(reason)));
    }
    Ok(chunks)
}

fn parse_error(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    #[derive(Deserialize)]
    struct Payload {
        error: Option<ErrorBody>,
    }
    #[derive(Deserialize)]
    struct ErrorBody {
        message: Option<String>,
    }

    let payload: Payload = serde_json::from_str(data).map_err(ProviderError::Json)?;
    let message = payload
        .error
        .and_then(|e| e.message)
        .unwrap_or_else(|| data.to_string());
    Err(ProviderError::ApiError { status: 0, message })
}
