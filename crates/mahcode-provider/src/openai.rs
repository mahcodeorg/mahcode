//! OpenAI-compatible chat completions provider.
//!
//! Implements [`LlmProvider`] over OpenAI's `/v1/chat/completions` SSE
//! endpoint, supporting both OpenAI proper and WireLLM-compatible base URLs.
//!
//! The SSE parsing logic lives in [`parse_chat_completion_chunk`], a pure
//! function so it can be unit-tested deterministically without any network.

use crate::text_files::TextFiles;
use std::collections::BTreeMap;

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

/// Default OpenAI API base URL.
const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Configuration for an OpenAI-compatible provider.
#[derive(Clone, Debug)]
pub struct OpenAiConfig {
    /// API key used for bearer authentication.
    pub api_key: String,
    /// Base URL of the API, e.g. `https://api.openai.com/v1`.
    pub base_url: String,
    /// Optional organization id, sent as `OpenAI-Organization`.
    pub organization: Option<String>,
    /// Additional trusted headers for OpenAI-compatible gateways.
    pub request_headers: BTreeMap<String, String>,
    /// Optional header populated with the current conversation's session ID.
    pub session_id_headers: Vec<String>,
    /// Headers populated with the inference session ID of each request.
    /// These are enabled only by [`OpenAiConfig::with_opencode_compatibility`],
    /// which maps them onto OpenCode's `x-opencode-session` header.
    pub inference_session_id_headers: Vec<String>,
}

impl OpenAiConfig {
    /// Create a new config pointing at OpenAI's public API.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
            organization: None,
            request_headers: BTreeMap::new(),
            session_id_headers: Vec::new(),
            inference_session_id_headers: Vec::new(),
        }
    }

    /// Override the base URL (e.g. for custom proxies, local models, or OpenAI-compatible gateways).
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Set an optional organization id.
    pub fn with_organization(mut self, organization: impl Into<String>) -> Self {
        self.organization = Some(organization.into());
        self
    }

    /// Add a request header for a compatible provider or gateway.
    pub fn with_request_header(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.request_headers.insert(name.into(), value.into());
        self
    }

    /// Populate `header` with the session ID of each completion request.
    pub fn with_session_id_header(mut self, header: impl Into<String>) -> Self {
        self.session_id_headers.push(header.into());
        self
    }

    /// Configure the identity headers required by OpenCode's public inference
    /// endpoint. Keeping this in the provider config prevents endpoint routing
    /// code from needing to know the upstream's header names or identity value.
    pub fn with_opencode_compatibility(mut self) -> Self {
        self.request_headers
            .insert("x-opencode-client".to_string(), "mahcode".to_string());
        self.inference_session_id_headers = ["x-opencode-session"]
            .into_iter()
            .map(str::to_string)
            .collect();
        self
    }
}

// ---------------------------------------------------------------------------
// Provider
// ---------------------------------------------------------------------------

/// OpenAI-compatible chat completions provider.
pub struct OpenAiProvider {
    config: OpenAiConfig,
    client: reqwest::Client,
}

impl OpenAiProvider {
    /// Create a provider with a default [`reqwest::Client`].
    pub fn new(config: OpenAiConfig) -> Self {
        let client = reqwest::Client::new();
        Self { config, client }
    }

    /// Create a provider with a custom [`reqwest::Client`] (useful for tests).
    pub fn with_client(config: OpenAiConfig, client: reqwest::Client) -> Self {
        Self { config, client }
    }

    fn chat_completions_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        format!("{}/chat/completions", base)
    }

    /// Build the OpenAI chat-completions request body from a [`CompletionRequest`].
    pub(crate) fn build_request_body(&self, req: &CompletionRequest) -> serde_json::Value {
        // Prune raw base64 image payloads from historical user turns where the assistant
        // has already completed its response, reserving heavy image_url data only for
        // the active/latest user turn to save context window tokens and bandwidth.
        // Models without image input get no attached files either.
        let source = crate::image_policy::request_messages(req);
        let last_user_idx = source
            .iter()
            .rposition(|m| m.role == Role::User)
            .filter(|_| req.supports_images);
        let tool_images = crate::image_policy::image_message_indices(&source);
        let mut messages: Vec<ChatMessage> = Vec::with_capacity(source.len());
        let mut pending_images: Vec<ChatContentPart> = Vec::new();
        for (idx, m) in source.iter().enumerate() {
            // Tool-role content must be text, so images returned by a run of
            // tool calls follow it as one user message.
            if m.role != Role::Tool && !pending_images.is_empty() {
                messages.push(ChatMessage::tool_images(std::mem::take(&mut pending_images)));
            }
            let include_images = Some(idx) == last_user_idx;
            let files = if include_images { &req.text_files } else { &TextFiles::None };
            messages.push(ChatMessage::from_core_with_image_policy(m, files));
            if m.role == Role::Tool && tool_images.contains(&idx) {
                pending_images.extend(m.tool_results.iter().flat_map(|r| &r.images).map(|image| {
                    ChatContentPart::ImageUrl {
                        image_url: ImageUrlObject { url: image.data_url() },
                    }
                }));
            }
        }
        if !pending_images.is_empty() {
            messages.push(ChatMessage::tool_images(pending_images));
        }

        let tools: Vec<ChatTool> = req
            .tools
            .iter()
            .map(|t| ChatTool {
                r#type: "function".to_string(),
                function: ChatFunction {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    parameters: t.parameters.clone(),
                },
            })
            .collect();

        let reasoning_effort = req.thinking.as_ref().and_then(|tc| {
            if let Some(effort) = tc.effort.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
                let lower = effort.to_ascii_lowercase();
                let normalized = match lower.as_str() {
                    "low" => "low",
                    "medium" => "medium",
                    "high" => "high",
                    "xhigh" | "max" => "high",
                    _ => effort,
                };
                Some(normalized.to_string())
            } else {
                tc.budget_tokens.map(reasoning_effort_for_budget)
            }
        });

        serde_json::to_value(ChatCompletionRequest {
            model: req.model.clone(),
            messages,
            tools,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            temperature: req.temperature,
            max_tokens: req.max_tokens,
            reasoning_effort,
        })
        .expect("OpenAI request body is always serializable")
    }

    /// Map a non-success HTTP response to a [`ProviderError`].
    pub(crate) fn handle_error_response(&self, status: StatusCode, body: &str) -> ProviderError {
        crate::error::parse_error_response(status, body.as_bytes())
    }
}

impl OpenAiProvider {
    /// Build the HTTP request for a chat completion without sending it.
    pub fn build_http_request(
        &self,
        req: &CompletionRequest,
    ) -> Result<reqwest::Request, ProviderError> {
        let url = self.chat_completions_url();
        let body = self.build_request_body(req);
        debug!(
            target: "mahcode-provider::openai",
            url = %url,
            body = %body,
            "sending chat completion"
        );

        let api_key = self.config.api_key.trim();
        let mut request = self
            .client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);

        if !api_key.is_empty() {
            request = request.bearer_auth(api_key);
        }

        if let Some(org) = self.config.organization.as_deref() {
            request = request.header("OpenAI-Organization", org);
        }

        for (name, value) in &self.config.request_headers {
            request = request.header(name, value);
        }
        if let Some(session_id) = req.messages.first().map(|message| message.session_id) {
            for name in &self.config.session_id_headers {
                request = request.header(name, session_id.to_string());
            }
        }
        let inference_session_id = req
            .inference_session_id
            .clone()
            .unwrap_or_else(mahcode_core::inference_session_id);
        for name in &self.config.inference_session_id_headers {
            request = request.header(name, &inference_session_id);
        }

        request.build().map_err(ProviderError::Http)
    }
}

#[async_trait]
impl LlmProvider for OpenAiProvider {
    fn provider_name(&self) -> &'static str {
        "openai"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let request = self.build_http_request(req)?;
        let response = self
            .client
            .execute(request)
            .await
            .map_err(ProviderError::Http)?;
        let status = response.status();

        if !status.is_success() {
            let body_text = response.text().await.unwrap_or_default();
            warn!(
                target: "mahcode-provider::openai",
                status = %status,
                body = %body_text,
                "chat completion failed"
            );
            return Err(self.handle_error_response(status, &body_text));
        }

        let byte_stream = response.bytes_stream();
        let event_stream = byte_stream.eventsource();

        let chunk_stream = event_stream
            .map(|event_result| match event_result {
                Ok(event) => parse_chat_completion_chunk(&event.data),
                Err(e) => vec![Err(ProviderError::Stream(e.to_string()))],
            })
            .flat_map(futures_util::stream::iter)
            .boxed();

        Ok(chunk_stream)
    }
}

// ---------------------------------------------------------------------------
// OpenAI request serialization
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct ChatCompletionRequest {
    model: String,
    messages: Vec<ChatMessage>,
    tools: Vec<ChatTool>,
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[derive(Serialize)]
struct ChatMessage {
    role: String,
    content: ChatContent,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OpenAiToolCallPayload>>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ChatContent {
    Text(String),
    Parts(Vec<ChatContentPart>),
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum ChatContentPart {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image_url")]
    ImageUrl { image_url: ImageUrlObject },
}

#[derive(Serialize)]
struct ImageUrlObject {
    url: String,
}

pub(crate) fn find_image_files_in_text(text: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let exts = [".png", ".jpg", ".jpeg", ".webp", ".gif"];
    let lower = text.to_lowercase();

    for ext in &exts {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(ext) {
            let ext_end = search_from + pos + ext.len();
            let prefix = &text[..ext_end];

            let mut candidates = Vec::new();
            if let Some(q) = prefix.rfind(['\'', '"']) {
                candidates.push(&prefix[q + 1..]);
            }
            // Windows paths start with a drive, not with `/`. They
            // come first: without its drive the same text may name a file too.
            #[cfg(windows)]
            candidates.extend(windows_path_starts(prefix).map(|at| &prefix[at..]));
            if let Some(s) = prefix.rfind(" /") {
                candidates.push(&prefix[s + 1..]);
            }
            if prefix.starts_with('/') || prefix.starts_with('~') {
                candidates.push(prefix);
            }
            // Candidate starting at any '/' or '~'
            let mut slash_from = 0;
            while let Some(rel_slash) = prefix[slash_from..].find(['/', '~']) {
                let slash_idx = slash_from + rel_slash;
                candidates.push(&prefix[slash_idx..]);
                slash_from = slash_idx + 1;
            }
            let mut cur = prefix;
            for _ in 0..10 {
                candidates.push(cur);
                if let Some(space_idx) = cur.rfind(' ') {
                    cur = &cur[..space_idx];
                } else {
                    break;
                }
            }

            for cand in candidates {
                let clean = cand.trim_matches(|c| {
                    c == '\'' || c == '"' || c == '(' || c == ')' || c == '<' || c == '>' || c == '`' || c == '[' || c == ']'
                });
                let path = if clean.starts_with("~/") || (cfg!(windows) && clean.starts_with("~\\")) {
                    std::env::home_dir()
                        .map(|h| h.join(&clean[2..]))
                        .unwrap_or_else(|| std::path::PathBuf::from(clean))
                } else {
                    std::path::PathBuf::from(clean)
                };
                if !is_share(clean) && path.is_file() {
                    if !found.contains(&path) {
                        found.push(path);
                    }
                    break;
                }
            }

            search_from = ext_end;
        }
    }
    found
}

/// Where `C:\…` or `C:/…` may begin in `text`.
#[cfg(windows)]
fn windows_path_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(2)).filter(move |&at| {
        bytes[at].is_ascii_alphabetic()
            && bytes[at + 1] == b':'
            && matches!(bytes[at + 2], b'\\' | b'/')
            && text.is_char_boundary(at)
    })
}

/// Whether `path` names another computer. Windows would connect to it, and
/// sign in, only to see whether the file is there; a URL reads this way too.
fn is_share(path: &str) -> bool {
    let mut start = path.chars().take(2);
    cfg!(windows) && (0..2).all(|_| matches!(start.next(), Some('\\' | '/')))
}

impl ChatMessage {
    /// A user message carrying the images returned by preceding tool calls.
    fn tool_images(images: Vec<ChatContentPart>) -> Self {
        let mut parts = vec![ChatContentPart::Text {
            text: "Images returned by the tool calls above:".to_string(),
        }];
        parts.extend(images);
        Self {
            role: "user".to_string(),
            content: ChatContent::Parts(parts),
            tool_call_id: None,
            tool_calls: None,
        }
    }

    #[allow(dead_code)]
    fn from_core(message: &Message) -> Self {
        Self::from_core_with_image_policy(message, &TextFiles::Anywhere)
    }

    fn from_core_with_image_policy(message: &Message, files: &TextFiles) -> Self {
        let role = match message.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
        .to_string();
        let tool_call_id = if message.role == Role::Tool {
            message.tool_results.first().map(|r| r.call_id.clone())
        } else {
            None
        };
        let tool_calls = if message.role == Role::Assistant && !message.tool_calls.is_empty() {
            Some(
                message
                    .tool_calls
                    .iter()
                    .map(|tc| OpenAiToolCallPayload {
                        id: tc.id.clone(),
                        r#type: "function".to_string(),
                        function: OpenAiFunctionCall {
                            name: tc.name.clone(),
                            arguments: serde_json::to_string(&tc.arguments)
                                .expect("tool call arguments are always serializable"),
                        },
                    })
                    .collect(),
            )
        } else {
            None
        };

        let content = if message.role == Role::User && *files != TextFiles::None {
            let mut parts = Vec::new();
            let mut has_image = false;
            let image_files = find_image_files_in_text(&message.content);
            for p in &image_files {
                if let Some(ext) = p.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()) {
                    if let Some(bytes) = files.read(p) {
                        use base64::Engine;
                        let mime = match ext.as_str() {
                            "jpg" | "jpeg" => "image/jpeg",
                            "png" => "image/png",
                            "webp" => "image/webp",
                            "gif" => "image/gif",
                            _ => "application/octet-stream",
                        };
                        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                        let data_url = format!("data:{};base64,{}", mime, b64);
                        parts.push(ChatContentPart::ImageUrl {
                            image_url: ImageUrlObject { url: data_url },
                        });
                        has_image = true;
                    }
                }
            }
            if has_image {
                parts.insert(0, ChatContentPart::Text { text: message.content.clone() });
                ChatContent::Parts(parts)
            } else {
                ChatContent::Text(message.content.clone())
            }
        } else {
            ChatContent::Text(message.content.clone())
        };

        Self {
            role,
            content,
            tool_call_id,
            tool_calls,
        }
    }
}

/// A single assistant tool call in OpenAI's request format:
/// `{"id": "...", "type": "function", "function": {"name": "...", "arguments": "..."}}`.
#[derive(Serialize)]
struct OpenAiToolCallPayload {
    id: String,
    #[serde(rename = "type")]
    r#type: String,
    function: OpenAiFunctionCall,
}

/// The nested `function` object of an OpenAI assistant tool call.
#[derive(Serialize)]
struct OpenAiFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Serialize)]
struct ChatTool {
    r#type: String,
    function: ChatFunction,
}

#[derive(Serialize)]
struct ChatFunction {
    name: String,
    description: String,
    parameters: serde_json::Value,
}

// ---------------------------------------------------------------------------
// OpenAI response (SSE chunk) parsing
// ---------------------------------------------------------------------------

/// Parse a single SSE `data:` payload into zero or more stream chunks.
///
/// This is a pure function so it can be unit-tested without any network.
pub(crate) fn parse_chat_completion_chunk(data: &str) -> Vec<Result<StreamChunk, ProviderError>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed == "[DONE]" {
        return vec![Ok(StreamChunk::Done(None))];
    }

    let value: serde_json::Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(e) => return vec![Err(ProviderError::Json(e))],
    };
    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        return vec![Err(crate::error::stream_error(error))];
    }
    let chunk: ChatCompletionChunk = match serde_json::from_value(value) {
        Ok(c) => c,
        Err(e) => return vec![Err(ProviderError::Json(e))],
    };

    let mut events: Vec<Result<StreamChunk, ProviderError>> = Vec::new();

    let mut truncated = None;
    for choice in chunk.choices {
        truncated = choice
            .finish_reason
            .filter(|reason| crate::types::is_length_limit_reason(reason))
            .or(truncated);
        let delta = choice.delta;
        let reasoning = delta
            .reasoning_content
            .filter(|s| !s.is_empty())
            .or_else(|| delta.reasoning.filter(|s| !s.is_empty()));
        if let Some(reasoning) = reasoning {
            events.push(Ok(StreamChunk::Thinking(reasoning)));
        }
        if let Some(content) = delta.content.filter(|s| !s.is_empty()) {
            events.push(Ok(StreamChunk::Content(content)));
        }
        if let Some(tool_calls) = delta.tool_calls {
            for tc in tool_calls {
                let function = tc.function;
                events.push(Ok(StreamChunk::ToolCall(ToolCallDelta {
                    index: tc.index.unwrap_or(ToolCallDelta::UNNUMBERED),
                    id: tc.id,
                    name: function.as_ref().and_then(|f| f.name.clone()),
                    arguments_delta: function
                        .as_ref()
                        .and_then(|f| f.arguments.as_deref())
                        .unwrap_or_default()
                        .to_string(),
                })));
            }
        }
    }

    if let Some(usage) = chunk.usage {
        let detail = |field: &Option<TokenDetailCounts>, key: &str| {
            field
                .as_ref()
                .and_then(|d| {
                    if key == "reasoning_tokens" {
                        d.reasoning_tokens
                    } else {
                        d.cached
                    }
                })
                .unwrap_or_default()
        };
        let (allowance, list_cost) = usage
            .opencode
            .as_ref()
            .map(|b| (b.allowance, b.list_cost))
            .unwrap_or((None, None));
        events.push(Ok(StreamChunk::Usage(TokenUsage {
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
            reasoning_tokens: detail(&usage.completion_tokens_details, "reasoning_tokens"),
            cache_read_tokens: detail(&usage.prompt_tokens_details, "cached"),
            cache_write_tokens: 0,
            cost_nanos: allowance.map(nanos).unwrap_or_default(),
            list_cost_nanos: list_cost.map(nanos).unwrap_or_default(),
            ..Default::default()
        })));
    }

    // Only a length stop is reported early; `[DONE]` ends every stream.
    if let Some(reason) = truncated {
        events.push(Ok(StreamChunk::Done(Some(reason))));
    }

    events
}

#[derive(Deserialize, Default)]
struct ChatCompletionChunk {
    choices: Vec<ChoiceDelta>,
    #[serde(default)]
    usage: Option<ChunkUsage>,
}

#[derive(Deserialize, Default)]
struct ChoiceDelta {
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct Delta {
    #[serde(default)]
    reasoning_content: Option<String>,
    /// Some gateways send `reasoning` instead of (or alongside)
    /// `reasoning_content`; kept as a separate field because a serde alias
    /// fails with "duplicate field" when both keys are present.
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<ToolCallChunk>>,
}

#[derive(Deserialize, Default)]
struct ToolCallChunk {
    /// Left out by some OpenAI-compatible endpoints (Gemini among them).
    #[serde(default)]
    index: Option<usize>,
    id: Option<String>,
    #[serde(default, rename = "function")]
    function: Option<ToolFunctionChunk>,
}

#[derive(Deserialize, Default)]
struct ToolFunctionChunk {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct ChunkUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    #[allow(dead_code)]
    #[serde(default)]
    total_tokens: u64,
    #[serde(default)]
    prompt_tokens_details: Option<TokenDetailCounts>,
    #[serde(default)]
    completion_tokens_details: Option<TokenDetailCounts>,
    /// OpenCode Go billing: `allowance` is the dollars charged against the
    /// plan pool; `list_cost` the undiscounted list price.
    #[serde(default)]
    opencode: Option<OpenCodeUsageBilling>,
}

#[derive(Deserialize, Default)]
struct TokenDetailCounts {
    #[serde(default, alias = "cached_tokens")]
    cached: Option<u64>,
    #[serde(default)]
    reasoning_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct OpenCodeUsageBilling {
    #[serde(default)]
    allowance: Option<f64>,
    #[serde(default)]
    list_cost: Option<f64>,
}

/// Convert dollars into nano-dollars (`x * 1e9`), rounding; `None`/NaN clamp to 0.
pub(crate) fn nanos(dollars: f64) -> u64 {
    if !dollars.is_finite() {
        return 0;
    }
    (dollars * 1e9).round().clamp(0.0, u64::MAX as f64) as u64
}

/// Map a token budget to an OpenAI `reasoning_effort` value.
fn reasoning_effort_for_budget(budget_tokens: u32) -> String {
    match budget_tokens {
        0..=2_048 => "low".to_string(),
        2_049..=8_192 => "medium".to_string(),
        _ => "high".to_string(),
    }
}
