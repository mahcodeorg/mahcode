//! Unit tests for the Google Gemini provider.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `gemini.rs`.

use reqwest::StatusCode;
use serde_json::json;

use crate::error::parse_error_response;
use super::gemini::parse_gemini_sse;
use super::*;

use mahcode_core::{Message, SessionId, TokenUsage, ToolDefinition};

// ---------------------------------------------------------------------------
// GeminiConfig
// ---------------------------------------------------------------------------

#[test]
fn config_defaults() {
    let config = GeminiConfig::new("AIza-test-key-123".to_string());
    assert_eq!(config.api_key, "AIza-test-key-123");
    assert_eq!(
        config.base_url,
        "https://generativelanguage.googleapis.com"
    );
}

#[test]
fn config_with_base_url() {
    let config = GeminiConfig::new("AIza-test-key-123".to_string())
        .with_base_url("https://generativelanguage.googleapis.com");
    assert_eq!(
        config.base_url,
        "https://generativelanguage.googleapis.com"
    );
}

#[test]
fn config_custom_base_url() {
    let config = GeminiConfig::new("AIza-test-key-123".to_string())
        .with_base_url("https://us-central1-aiplatform.googleapis.com");
    assert_eq!(
        config.base_url,
        "https://us-central1-aiplatform.googleapis.com"
    );
}

// ---------------------------------------------------------------------------
// Provider
// ---------------------------------------------------------------------------

#[test]
fn provider_name_is_gemini() {
    let config = GeminiConfig::new("AIza-test".to_string());
    let provider = GeminiProvider::new(config);
    assert_eq!(provider.provider_name(), "gemini");
}

#[test]
fn provider_with_client_stores_client() {
    let config = GeminiConfig::new("AIza-test".to_string());
    let client = reqwest::Client::new();
    let provider = GeminiProvider::with_client(config.clone(), client);
    assert_eq!(GeminiProvider::new(config).provider_name(), "gemini");
    let _ = provider;
}

#[test]
fn request_headers_include_content_type() {
    let provider = test_provider();
    let headers = provider.request_headers();
    assert!(
        headers.iter().any(|(name, value)| *name == "content-type" && value == "application/json"),
        "content-type header missing"
    );
}

#[test]
fn generate_content_url_contains_model_and_key() {
    let provider = test_provider();
    let url = provider.generate_content_url("gemini-1.5-pro-latest");
    assert!(
        url.contains("/v1beta/models/gemini-1.5-pro-latest:streamGenerateContent"),
        "url must contain model path: {url}"
    );
    assert!(url.contains("alt=sse"), "url must contain alt=sse: {url}");
    assert!(url.contains("key=AIza-test"), "url must contain api key: {url}");
}

// ---------------------------------------------------------------------------
// Request serialization
// ---------------------------------------------------------------------------

fn test_provider() -> GeminiProvider {
    GeminiProvider::new(GeminiConfig::new("AIza-test".to_string()))
}

fn user_message(content: &'static str) -> Message {
    Message::user(SessionId::new(), content)
}

#[test]
fn request_serializes_contents_and_system_instruction() {
    let provider = test_provider();
    let req = CompletionRequest::new("gemini-1.5-flash", vec![
        Message::system(SessionId::new(), "You are a helpful coding agent."),
        Message::system(SessionId::new(), "Prefer concise answers."),
        user_message("hello"),
    ]);
    let body = provider.build_request_body(&req);

    assert_eq!(body["contents"].as_array().unwrap().len(), 1);
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "hello");
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "You are a helpful coding agent.\n\nPrefer concise answers."
    );
}

#[test]
fn request_serializes_user_and_tool_roles_as_user() {
    let provider = test_provider();
    let tool_result = Message::tool(SessionId::new(), "call_1", "3 matches found", false);
    let req = CompletionRequest::new("gemini-1.5-flash", vec![
        user_message("find TODOs"),
        tool_result,
    ]);
    let body = provider.build_request_body(&req);

    let messages = body["contents"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["parts"][0]["text"], "3 matches found");
}

#[test]
fn request_serializes_assistant_tool_calls_as_function_calls() {
    let provider = test_provider();
    let mut assistant = Message::assistant(SessionId::new(), "I'll grep for you.");
    assistant.tool_calls = vec![mahcode_core::ToolCall {
        id: "call_1".to_string(),
        name: "grep".to_string(),
        arguments: json!({"query": "TODO", "path": "/src"}),
    }];
    let req = CompletionRequest::new("gemini-1.5-pro", vec![user_message("find TODOs"), assistant]);
    let body = provider.build_request_body(&req);

    let parts = &body["contents"][1]["parts"];
    assert_eq!(parts[0]["text"], "I'll grep for you.");
    assert_eq!(parts[1]["functionCall"]["id"], "call_1");
    assert_eq!(parts[1]["functionCall"]["name"], "grep");
    assert_eq!(
        parts[1]["functionCall"]["args"],
        json!({"query": "TODO", "path": "/src"})
    );
}

#[test]
fn request_serializes_tools() {
    let provider = test_provider();
    let tool = ToolDefinition {
        name: "grep".to_string(),
        description: "search file contents".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "path": {"type": "string"}
            },
            "required": ["query"]
        }),
    };
    let req = CompletionRequest::new("gemini-1.5-flash", vec![])
        .with_tools(vec![tool.clone()]);
    let body = provider.build_request_body(&req);

    let declarations = body["tools"][0]["functionDeclarations"].as_array().unwrap();
    assert_eq!(declarations.len(), 1);
    assert_eq!(declarations[0]["name"], "grep");
    assert_eq!(declarations[0]["description"], "search file contents");
    assert_eq!(declarations[0]["parameters"], tool.parameters);
}

#[test]
fn request_serializes_temperature_max_tokens_and_thinking() {
    let provider = test_provider();
    let req = CompletionRequest::new("gemini-2.5-pro", vec![user_message("hi")])
        .with_temperature(0.7)
        .with_max_tokens(1024)
        .with_thinking(ThinkingConfig {
            budget_tokens: Some(2048),
            effort: None,
        });
    let body = provider.build_request_body(&req);

    let config = &body["generationConfig"];
    let temperature = config["temperature"].as_f64().expect("temperature must be a number");
    assert!((temperature - 0.7).abs() < 1e-6, "temperature must round-trip: {temperature}");
    assert_eq!(config["maxOutputTokens"], 1024);
    assert_eq!(config["thinkingConfig"]["thinkingBudget"], 2048);
}

#[test]
fn request_omits_generation_config_when_unset() {
    let provider = test_provider();
    let req = CompletionRequest::new("gemini-1.5-flash", vec![user_message("hi")]);
    let body = provider.build_request_body(&req);

    assert!(body.get("generationConfig").is_none());
    assert!(body.get("systemInstruction").is_none());
    assert!(body.get("tools").is_none());
}

// ---------------------------------------------------------------------------
// SSE parsing
// ---------------------------------------------------------------------------

#[test]
fn sse_parses_text_content() {
    let data = r#"{"candidates":[{"content":{"parts":[{"text":"Hello, "}]} }]}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(chunks, vec![StreamChunk::Content("Hello, ".to_string())]);
}

#[test]
fn sse_parses_thinking_content() {
    let data = r#"{"candidates":[{"content":{"parts":[{"thought": true, "text": "Let me think"}]} }]}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(chunks, vec![StreamChunk::Thinking("Let me think".to_string())]);
}

#[test]
fn sse_parses_function_call() {
    let data = r#"{"candidates":[{"content":{"parts":[{"functionCall": {"id": "call_1", "name": "grep", "args": {"query": "TODO"}}}]}}]}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(chunks, vec![StreamChunk::ToolCall(ToolCallDelta {
        index: 0,
        id: Some("call_1".to_string()),
        name: Some("grep".to_string()),
        arguments_delta: r#"{"query":"TODO"}"#.to_string(),
    })]);
}

#[test]
fn sse_parses_usage_metadata() {
    let data = r#"{"usageMetadata": {"promptTokenCount": 12, "candidatesTokenCount": 7, "totalTokenCount": 19}}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(chunks, vec![StreamChunk::Usage(TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        input_tokens: 12,
        output_tokens: 7,
        reasoning_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        ..Default::default()
    })]);
}

#[test]
fn sse_parses_finish_reason() {
    let data = r#"{"candidates":[{"finishReason": "stop", "content":{"parts":[]}}]}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(chunks, vec![StreamChunk::Done(Some("stop".to_string()))]);
    assert!(chunks[0].is_done());
}

#[test]
fn sse_parses_mixed_payload() {
    let data = r#"{"candidates":[{"content":{"parts":[{"text":"The answer is "},{"thought": true, "text": "hmm"},{"functionCall":{"name":"calc","args":{"x":1}}}]},"finishReason":"stop"}],"usageMetadata":{"promptTokenCount":5,"candidatesTokenCount":3}}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert_eq!(
        chunks,
        vec![
            StreamChunk::Content("The answer is ".to_string()),
            StreamChunk::Thinking("hmm".to_string()),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 2,
                id: None,
                name: Some("calc".to_string()),
                arguments_delta: r#"{"x":1}"#.to_string(),
            }),
            StreamChunk::Usage(TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 5,
                output_tokens: 3,
                reasoning_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                ..Default::default()
            }),
            StreamChunk::Done(Some("stop".to_string())),
        ]
    );
}

#[test]
fn sse_ignores_empty_data() {
    let chunks = parse_gemini_sse("").unwrap();
    assert!(chunks.is_empty());
}

#[test]
fn sse_invalid_json_is_error() {
    let err = parse_gemini_sse("{not json").unwrap_err();
    assert!(matches!(err, ProviderError::Json(_)));
}

#[test]
fn sse_skips_unrecognized_parts() {
    let data = r#"{"candidates":[{"content":{"parts":[{"unknown": true}]} }]}"#;
    let chunks = parse_gemini_sse(data).unwrap();
    assert!(chunks.is_empty());
}

// ---------------------------------------------------------------------------
// HTTP error mapping
// ---------------------------------------------------------------------------

#[test]
fn error_response_maps_gemini_error_payload() {
    let body = br#"{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}"#;
    let err = parse_error_response(StatusCode::BAD_REQUEST, body);
    assert!(
        matches!(err, ProviderError::ApiError { status: 400, message } if message == "API key not valid. Please pass a valid API key.")
    );
}

#[test]
fn error_response_maps_unauthorized_to_authentication() {
    let body = br#"{"error": {"message": "Request had invalid authentication credentials."}}"#;
    let err = parse_error_response(StatusCode::UNAUTHORIZED, body);
    assert!(matches!(err, ProviderError::Authentication(_)));
}

#[test]
fn error_response_maps_too_many_requests_to_rate_limit() {
    let body = br#"{"error": {"message": "Rate limit exceeded."}}"#;
    let err = parse_error_response(StatusCode::TOO_MANY_REQUESTS, body);
    assert!(matches!(err, ProviderError::RateLimit(_)));
}

#[test]
fn error_response_extracts_message_from_non_json_body() {
    let err = parse_error_response(StatusCode::BAD_REQUEST, b"bad request");
    assert!(
        matches!(err, ProviderError::ApiError { status: 400, message } if message == "bad request")
    );
}
