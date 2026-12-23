//! ChatGPT plan inference via the public Responses API.
//!
//! This provider is separate from the OpenAI Chat Completions provider. It
//! obtains an app-owned OAuth access token and requires a terminal
//! `response.completed` event before reporting a successful stream.

use std::path::PathBuf;

use async_trait::async_trait;
use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    chatgpt_auth,
    error::ProviderError,
    traits::{BoxStreamChunk, LlmProvider},
    types::{CompletionRequest, StreamChunk, ToolCallDelta},
};
use mahcode_core::{Role, TokenUsage};

const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";

pub struct ChatGptProvider {
    config_dir: PathBuf,
    client: reqwest::Client,
}

#[cfg(test)]
#[path = "chatgpt_tests.rs"]
mod tests;

impl ChatGptProvider {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            client: reqwest::Client::new(),
        }
    }

    pub fn with_client(config_dir: PathBuf, client: reqwest::Client) -> Self {
        Self { config_dir, client }
    }

    /// Serialize the supported request subset. System roles are mapped to
    /// developer messages; unsupported sampling and output caps are omitted.
    pub fn build_request_body(req: &CompletionRequest) -> Value {
        let mut input = Vec::new();
        let source = crate::image_policy::request_messages(req);
        let with_images = crate::image_policy::image_message_indices(&source);
        let mut pending_images: Vec<Value> = Vec::new();
        for (index, message) in source.iter().enumerate() {
            if message.role != Role::Tool && !pending_images.is_empty() {
                input.push(tool_images_message(std::mem::take(&mut pending_images)));
            }
            match message.role {
                Role::System => input.push(json!({"role":"developer", "content":message.content})),
                Role::User => input.push(json!({"role":"user", "content":message.content})),
                Role::Assistant => {
                    if !message.content.is_empty() {
                        input.push(json!({"role":"assistant", "content":message.content}));
                    }
                    for call in &message.tool_calls {
                        input.push(json!({"type":"function_call", "call_id":call.id, "name":call.name, "arguments":call.arguments.to_string()}));
                    }
                }
                Role::Tool => {
                    for result in &message.tool_results {
                        input.push(json!({"type":"function_call_output", "call_id":result.call_id, "output":result.output}));
                        if with_images.contains(&index) {
                            pending_images.extend(result.images.iter().map(|image| {
                                json!({"type":"input_image", "image_url": image.data_url()})
                            }));
                        }
                    }
                }
            }
        }
        if !pending_images.is_empty() {
            input.push(tool_images_message(pending_images));
        }
        let tools: Vec<ResponseTool> = req
            .tools
            .iter()
            .map(|tool| ResponseTool {
                r#type: "function",
                name: &tool.name,
                description: &tool.description,
                parameters: &tool.parameters,
            })
            .collect();
        if !tools.is_empty() {
            input.push(json!({"type":"additional_tools", "role":"developer", "tools":tools}));
        }
        json!({"model":req.model, "input":input, "store":false, "stream":true})
    }
}

/// Images returned by tool calls travel in a user message right after the
/// tool outputs, since `function_call_output` is text in every API version.
fn tool_images_message(images: Vec<Value>) -> Value {
    let mut content = vec![json!({"type":"input_text", "text":"Images returned by the tool calls above:"})];
    content.extend(images);
    json!({"role":"user", "content":content})
}

#[derive(Serialize)]
struct ResponseTool<'a> {
    r#type: &'static str,
    name: &'a str,
    description: &'a str,
    parameters: &'a Value,
}

#[async_trait]
impl LlmProvider for ChatGptProvider {
    fn provider_name(&self) -> &'static str {
        "chatgpt"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        if req.model.trim().is_empty() {
            return Err(ProviderError::InvalidRequest(
                "ChatGPT model slug is empty".into(),
            ));
        }
        let token = chatgpt_auth::access_token(&self.config_dir)
            .await
            .map_err(|error| ProviderError::Authentication(error.to_string()))?;
        let body = Self::build_request_body(req);
        let response = self
            .client
            .post(RESPONSES_URL)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.bytes().await.unwrap_or_default();
            return Err(crate::error::parse_error_response(status, &body));
        }
        let events = response.bytes_stream().eventsource();
        let chunks = async_stream::try_stream! {
            let mut completed = false;
            futures_util::pin_mut!(events);
            while let Some(event) = events.next().await {
                let event = event.map_err(|e| ProviderError::Stream(e.to_string()))?;
                let (parsed, terminal) = parse_response_event(&event.data);
                for chunk in parsed { yield chunk?; }
                if terminal { completed = true; break; }
            }
            if !completed { Err::<(), _>(ProviderError::Stream("Responses stream ended without response.completed".into()))?; }
        };
        Ok(Box::pin(chunks))
    }
}

/// Parse one public Responses API SSE JSON event.
pub fn parse_response_event(data: &str) -> (Vec<Result<StreamChunk, ProviderError>>, bool) {
    let value: Value = match serde_json::from_str(data) {
        Ok(value) => value,
        Err(error) => {
            return (
                vec![Err(ProviderError::Stream(format!(
                    "invalid Responses event JSON: {error}"
                )))],
                false,
            );
        }
    };
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match event_type {
        "response.output_text.delta" => (
            value
                .get("delta")
                .and_then(Value::as_str)
                .map(|text| vec![Ok(StreamChunk::Content(text.to_string()))])
                .unwrap_or_default(),
            false,
        ),
        "response.function_call_arguments.delta" => {
            let delta = ToolCallDelta {
                index: value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .unwrap_or_default() as usize,
                id: None,
                name: None,
                arguments_delta: value
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            };
            (vec![Ok(StreamChunk::ToolCall(delta))], false)
        }
        "response.output_item.added" => {
            let item = value.get("item").unwrap_or(&Value::Null);
            if item.get("type").and_then(Value::as_str) == Some("function_call") {
                let delta = ToolCallDelta {
                    index: value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or_default() as usize,
                    id: item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    name: item.get("name").and_then(Value::as_str).map(str::to_string),
                    arguments_delta: item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                };
                (vec![Ok(StreamChunk::ToolCall(delta))], false)
            } else {
                (Vec::new(), false)
            }
        }
        "response.completed" => {
            let usage = value.pointer("/response/usage").map(|usage| {
                StreamChunk::Usage(TokenUsage {
                    input_tokens: usage
                        .get("input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                    output_tokens: usage
                        .get("output_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                    reasoning_tokens: usage
                        .pointer("/output_tokens_details/reasoning_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                    cache_read_tokens: usage
                        .pointer("/input_tokens_details/cached_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                    cache_write_tokens: 0,
                    cost_nanos: 0,
                    list_cost_nanos: 0,
                    ..Default::default()
                })
            });
            let mut chunks = usage.map(|chunk| vec![Ok(chunk)]).unwrap_or_default();
            chunks.push(Ok(StreamChunk::Done(Some("completed".into()))));
            (chunks, true)
        }
        "response.failed" | "error" => {
            let error = value
                .pointer("/response/error")
                .or_else(|| value.get("error"))
                .filter(|error| !error.is_null())
                .cloned()
                .unwrap_or_else(|| {
                    serde_json::json!({
                        "code": value.get("code"),
                        "message": value.get("message").and_then(Value::as_str)
                            .unwrap_or("Responses API request failed"),
                    })
                });
            (vec![Err(crate::error::stream_error(&error))], false)
        }
        "response.incomplete" => {
            let reason = value
                .pointer("/response/incomplete_details/reason")
                .and_then(Value::as_str)
                .unwrap_or("unknown reason");
            (
                vec![Err(ProviderError::Stream(format!(
                    "Responses API response incomplete: {reason}"
                )))],
                false,
            )
        }
        _ => (Vec::new(), false),
    }
}
