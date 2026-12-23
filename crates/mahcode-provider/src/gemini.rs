//! Google Gemini streaming provider.
//!
//! Implements [`LlmProvider`] over Google's Gemini API
//! [`streamGenerateContent`](https://ai.google.dev/gemini-api/docs) endpoint
//! with SSE transport, supporting Gemini 1.5, 2.0, and 2.5 models, thinking
//! mode, function calling (tools), and usage metadata demuxing.
//!
//! SSE parsing lives in [`parse_gemini_sse`], a pure function so it can be
//! unit-tested deterministically without any network.

use async_trait::async_trait;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::Serialize;
use tracing::{debug, warn};

use crate::error::ProviderError;
use crate::traits::{BoxStreamChunk, LlmProvider};
use crate::types::{CompletionRequest, StreamChunk, ToolCallDelta};
use mahcode_core::{Message, Role, TokenUsage};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Default Gemini API base URL.
const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com";

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Configuration for a Gemini provider.
#[derive(Clone, Debug)]
pub struct GeminiConfig {
    /// API key, sent as the `key` query parameter on every request.
    pub api_key: String,
    /// Base URL of the API, e.g. `https://generativelanguage.googleapis.com`.
    pub base_url: String,
}

impl GeminiConfig {
    /// Create a new config pointing at Google's public Gemini API.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
        }
    }

    /// Override the base URL (e.g. for proxies or regional endpoints).
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }
}

// ---------------------------------------------------------------------------
// Provider
// ---------------------------------------------------------------------------

/// Google Gemini streaming client.
pub struct GeminiProvider {
    config: GeminiConfig,
    client: reqwest::Client,
}

impl GeminiProvider {
    /// Create a provider with a default [`reqwest::Client`].
    pub fn new(config: GeminiConfig) -> Self {
        let client = reqwest::Client::new();
        Self { config, client }
    }

    /// Create a provider with a custom [`reqwest::Client`] (useful for tests).
    pub fn with_client(config: GeminiConfig, client: reqwest::Client) -> Self {
        Self { config, client }
    }

    /// URL of the `streamGenerateContent` endpoint for `model`.
    pub(crate) fn generate_content_url(&self, model: &str) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        format!(
            "{base}/v1beta/models/{model}:streamGenerateContent?alt=sse&key={}",
            self.config.api_key
        )
    }

    /// Headers sent with every Gemini request.
    pub(crate) fn request_headers(&self) -> Vec<(&'static str, String)> {
        vec![("content-type", "application/json".to_string())]
    }

    /// Build the Gemini `streamGenerateContent` request body from a [`CompletionRequest`].
    pub(crate) fn build_request_body(&self, req: &CompletionRequest) -> serde_json::Value {
        // System messages are lifted into a top-level `systemInstruction`.
        let system_text: String = req
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str())
            .collect::<Vec<&str>>()
            .join("\n\n");
        let system_instruction =
            (!system_text.is_empty()).then_some(SystemInstruction {
                parts: vec![Part::Text {
                    text: system_text,
                }],
            });

        let source = crate::image_policy::request_messages(req);
        let with_images = crate::image_policy::image_message_indices(&source);
        let contents: Vec<Content> = source
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role != Role::System)
            .map(|(index, m)| content_from_core(m, with_images.contains(&index)))
            .collect();

        let generation_config = match (
            req.temperature,
            req.max_tokens,
            req.thinking.as_ref().and_then(|config| config.budget_tokens),
        ) {
            (None, None, None) => None,
            (temperature, max_tokens, thinking_budget) => Some(GenerationConfig {
                temperature,
                max_output_tokens: max_tokens,
                thinking_config: thinking_budget.map(|budget| ThinkingConfig {
                    thinking_budget: budget,
                }),
            }),
        };

        let tools = (!req.tools.is_empty()).then(|| {
            vec![Tool {
                function_declarations: req
                    .tools
                    .iter()
                    .map(|t| FunctionDeclaration {
                        name: t.name.clone(),
                        description: t.description.clone(),
                        parameters: t.parameters.clone(),
                    })
                    .collect(),
            }]
        });

        serde_json::to_value(GenerateContentRequest {
            contents,
            system_instruction,
            generation_config,
            tools,
        })
        .expect("Gemini request body is always serializable")
    }

    /// Map a non-success HTTP response to a [`ProviderError`].
    pub(crate) fn handle_error_response(&self, status: StatusCode, body: &str) -> ProviderError {
        crate::error::parse_error_response(status, body.as_bytes())
    }
}

#[async_trait]
impl LlmProvider for GeminiProvider {
    fn provider_name(&self) -> &'static str {
        "gemini"
    }

    async fn stream(
        &self,
        req: &CompletionRequest,
    ) -> Result<BoxStreamChunk, ProviderError> {
        let url = self.generate_content_url(&req.model);
        let body = self.build_request_body(req);
        debug!(
            target: "mahcode-provider::gemini",
            url = %url,
            body = %body,
            "sending streamGenerateContent request"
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
                target: "mahcode-provider::gemini",
                status = %status,
                body = %body_text,
                "streamGenerateContent request failed"
            );
            return Err(self.handle_error_response(status, &body_text));
        }

        let byte_stream = response.bytes_stream();
        let event_stream = byte_stream.eventsource();

        let chunk_stream = event_stream
            .map(|event_result| match event_result {
                Ok(event) => match parse_gemini_sse(&event.data) {
                    Ok(chunks) => chunks.into_iter().map(Ok).collect::<Vec<_>>(),
                    Err(e) => vec![Err(e)],
                },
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
struct GenerateContentRequest {
    contents: Vec<Content>,
    #[serde(rename = "systemInstruction")]
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<SystemInstruction>,
    #[serde(rename = "generationConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_config: Option<GenerationConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<Tool>>,
}

/// A single message content block: `{"role": "...", "parts": [...]}`.
#[derive(Serialize)]
struct Content {
    role: String,
    parts: Vec<Part>,
}

/// A single part of a Gemini message content.
#[derive(Serialize)]
#[serde(untagged)]
enum Part {
    Text { text: String },
    FunctionCall {
        #[serde(rename = "functionCall")]
        function_call: FunctionCallPayload,
    },
    InlineData {
        #[serde(rename = "inlineData")]
        inline_data: InlineDataPayload,
    },
}

/// Base64 media carried inline: `{"inlineData": {"mimeType", "data"}}`.
#[derive(Serialize)]
struct InlineDataPayload {
    #[serde(rename = "mimeType")]
    mime_type: String,
    data: String,
}

/// A function call carried in an assistant message part.
#[derive(Serialize)]
struct FunctionCallPayload {
    id: String,
    name: String,
    args: serde_json::Value,
}

/// Tool declaration advertised to Gemini: `{"functionDeclarations": [...]}`.
#[derive(Serialize)]
struct Tool {
    #[serde(rename = "functionDeclarations")]
    function_declarations: Vec<FunctionDeclaration>,
}

/// A single function declaration: `{"name", "description", "parameters"}`.
#[derive(Serialize)]
struct FunctionDeclaration {
    name: String,
    description: String,
    parameters: serde_json::Value,
}

/// `generationConfig`: sampling temperature, output cap, thinking budget.
#[derive(Serialize)]
struct GenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(rename = "maxOutputTokens")]
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(rename = "thinkingConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking_config: Option<ThinkingConfig>,
}

/// `thinkingConfig`: `{"thinkingBudget": N}`.
#[derive(Serialize)]
struct ThinkingConfig {
    #[serde(rename = "thinkingBudget")]
    thinking_budget: u32,
}

/// `systemInstruction`: `{"parts": [{ "text": "..." }]}`.
#[derive(Serialize)]
struct SystemInstruction {
    parts: Vec<Part>,
}

/// Convert a core [`Message`] into a Gemini content block.
///
/// Gemini only knows the `user` and `model` roles, so `user` and `tool`
/// messages are emitted as `user`, and assistant messages as `model`.
/// Assistant tool calls become `functionCall` parts.
fn content_from_core(message: &Message, include_images: bool) -> Content {
    let role = match message.role {
        Role::User | Role::Tool => "user",
        Role::Assistant => "model",
        Role::System => "model", // filtered out by callers
    }
    .to_string();

    let mut parts = Vec::new();
    if !message.content.is_empty() {
        parts.push(Part::Text {
            text: message.content.clone(),
        });
    }
    if include_images {
        for image in message.tool_results.iter().flat_map(|r| &r.images) {
            parts.push(Part::InlineData {
                inline_data: InlineDataPayload {
                    mime_type: image.media_type.clone(),
                    data: image.data.clone(),
                },
            });
        }
    }
    for tool_call in &message.tool_calls {
        parts.push(Part::FunctionCall {
            function_call: FunctionCallPayload {
                id: tool_call.id.clone(),
                name: tool_call.name.clone(),
                args: tool_call.arguments.clone(),
            },
        });
    }

    Content { role, parts }
}

// ---------------------------------------------------------------------------
// Response (SSE) parsing
// ---------------------------------------------------------------------------

/// Parse a single Gemini SSE `data:` payload into zero or more stream chunks.
///
/// Gemini frames look like:
///
/// ```text
/// data: {"candidates":[{"content":{"parts":[{"text":"Hello"}]}}],"usageMetadata":{"promptTokenCount":"5","candidatesTokenCount":"3"}}
/// ```
///
/// This is a pure function so it can be unit-tested without any network.
pub fn parse_gemini_sse(data: &str) -> Result<Vec<StreamChunk>, ProviderError> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let value: serde_json::Value = serde_json::from_str(trimmed).map_err(ProviderError::Json)?;

    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        return Err(crate::error::stream_error(error));
    }

    let mut chunks = Vec::new();
    let mut finish_reason: Option<String> = None;

    if let Some(candidates) = value.get("candidates").and_then(|v| v.as_array()) {
        for candidate in candidates {
            // Content parts stream first; the finish reason terminates the
            // candidate (and typically the whole stream) after them.
            if let Some(content) = candidate.get("content").and_then(|v| v.as_object()) {
                if let Some(parts) = content.get("parts").and_then(|v| v.as_array()) {
                    for (index, part) in parts.iter().enumerate() {
                        if let Some(chunk) = parse_part(index, part)? {
                            chunks.push(chunk);
                        }
                    }
                }
            }
            if let Some(reason) = candidate.get("finishReason").and_then(|v| v.as_str()) {
                finish_reason = Some(reason.to_string());
            }
        }
    }

    // Usage metadata lives outside the candidate list and is demuxed into its
    // own chunk, reported before the terminal `Done` chunk like the other
    // providers do.
    if let Some(usage) = value.get("usageMetadata").and_then(|v| v.as_object()) {
        chunks.push(StreamChunk::Usage(TokenUsage {
            input_tokens: usage
                .get("promptTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("candidatesTokenCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            reasoning_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            cost_nanos: 0,
            list_cost_nanos: 0,
            ..Default::default()
        }));
    }

    if let Some(reason) = finish_reason {
        chunks.push(StreamChunk::Done(Some(reason)));
    }

    Ok(chunks)
}

/// Parse a single `parts[]` entry into a stream chunk, when recognized.
///
/// - `thought == true` → [`StreamChunk::Thinking`] (Gemini 2.0 / 2.5 thinking)
/// - `text` → [`StreamChunk::Content`]
/// - `functionCall` → [`StreamChunk::ToolCall`]
/// - anything else → ignored
fn parse_part(
    index: usize,
    part: &serde_json::Value,
) -> Result<Option<StreamChunk>, ProviderError> {
    if part.get("thought").and_then(|v| v.as_bool()) == Some(true) {
        let text = part.get("text").and_then(|v| v.as_str()).unwrap_or("");
        return Ok(Some(StreamChunk::Thinking(text.to_string())));
    }

    if let Some(function_call) = part.get("functionCall").and_then(|v| v.as_object()) {
        let name = function_call.get("name").and_then(|v| v.as_str()).map(String::from);
        let call_id = function_call.get("id").and_then(|v| v.as_str()).map(String::from);
        let arguments_delta = function_call
            .get("args")
            .map(|args| serde_json::to_string(args).unwrap_or_default())
            .unwrap_or_default();
        return Ok(Some(StreamChunk::ToolCall(ToolCallDelta {
            index,
            id: call_id,
            name,
            arguments_delta,
        })));
    }

    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
        return Ok(Some(StreamChunk::Content(text.to_string())));
    }

    Ok(None)
}
