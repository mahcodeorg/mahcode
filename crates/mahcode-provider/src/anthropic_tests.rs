//! Unit tests for the Anthropic Messages API provider.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `anthropic.rs`.

use serde_json::json;

use super::anthropic::parse_anthropic_sse;
use super::*;

use mahcode_core::{Message, SessionId, TokenUsage, ToolDefinition};

// ---------------------------------------------------------------------------
// AnthropicConfig
// ---------------------------------------------------------------------------

#[test]
fn config_defaults() {
    let config = AnthropicConfig::new("sk-ant-test-123".to_string());
    assert_eq!(config.api_key, "sk-ant-test-123");
    assert_eq!(config.base_url, "https://api.anthropic.com");
    assert_eq!(config.anthropic_version, "2023-06-01");
    assert_eq!(config.anthropic_beta, None);
}

#[test]
fn config_with_base_url() {
    let config = AnthropicConfig::new("sk-ant-test-123".to_string())
        .with_base_url("https://api.anthropic.com");
    assert_eq!(config.base_url, "https://api.anthropic.com");
}

#[test]
fn config_with_beta() {
    let config = AnthropicConfig::new("sk-ant-test-123".to_string())
        .with_beta("prompt-caching-2024-07-31".to_string());
    assert_eq!(
        config.anthropic_beta,
        Some("prompt-caching-2024-07-31".to_string())
    );
}

// ---------------------------------------------------------------------------
// Provider construction
// ---------------------------------------------------------------------------

#[test]
fn provider_name_is_anthropic() {
    let config = AnthropicConfig::new("sk-ant-test".to_string());
    let provider = AnthropicProvider::new(config);
    assert_eq!(provider.provider_name(), "anthropic");
}

#[test]
fn provider_with_client_stores_client() {
    let config = AnthropicConfig::new("sk-ant-test".to_string());
    let client = reqwest::Client::new();
    let provider = AnthropicProvider::with_client(config.clone(), client);
    assert_eq!(AnthropicProvider::new(config).provider_name(), "anthropic");
    let _ = provider;
}

#[test]
fn request_headers_include_api_key_and_version() {
    let provider = test_provider();
    let headers = provider.request_headers();
    assert!(
        headers
            .iter()
            .any(|(name, value)| *name == "x-api-key" && value == "sk-ant-test"),
        "x-api-key header missing"
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| *name == "anthropic-version" && value == "2023-06-01"),
        "anthropic-version header missing"
    );
    assert!(
        !headers.iter().any(|(name, _)| *name == "anthropic-beta"),
        "anthropic-beta header must not be present by default"
    );
}

#[test]
fn request_headers_include_beta_when_configured() {
    let provider = AnthropicProvider::new(
        AnthropicConfig::new("sk-ant-test".to_string()).with_beta("prompt-caching-2024-07-31"),
    );
    let headers = provider.request_headers();
    assert!(
        headers
            .iter()
            .any(|(name, value)| *name == "anthropic-beta" && value == "prompt-caching-2024-07-31"),
        "anthropic-beta header missing"
    );
}

#[test]
fn request_headers_include_content_type() {
    let provider = test_provider();
    let headers = provider.request_headers();
    assert!(
        headers
            .iter()
            .any(|(name, value)| *name == "content-type" && value == "application/json"),
        "content-type header missing"
    );
}

// ---------------------------------------------------------------------------
// Request serialization
// ---------------------------------------------------------------------------

fn test_provider() -> AnthropicProvider {
    AnthropicProvider::new(AnthropicConfig::new("sk-ant-test".to_string()))
}

fn user_message(content: &'static str) -> Message {
    Message::user(SessionId::new(), content)
}

#[test]
fn request_serializes_system_prompt_extraction() {
    let provider = test_provider();
    let req = CompletionRequest::new(
        "claude-3-5-sonnet-20241022",
        vec![
            Message::system(SessionId::new(), "You are a helpful coding agent."),
            Message::system(SessionId::new(), "Prefer concise answers."),
            user_message("hello"),
        ],
    );
    let body = provider.build_request_body(&req);

    assert_eq!(body["model"], "claude-3-5-sonnet-20241022");
    assert_eq!(body["stream"], true);
    assert_eq!(
        body["system"],
        "You are a helpful coding agent.\n\nPrefer concise answers."
    );
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "hello");
}

#[test]
fn request_serializes_user_and_assistant_messages() {
    let provider = test_provider();
    let mut assistant = Message::assistant(SessionId::new(), "I'll run grep for you.");
    assistant.tool_calls = vec![mahcode_core::ToolCall {
        id: "call_1".to_string(),
        name: "grep".to_string(),
        arguments: json!({"query": "TODO", "path": "/src"}),
    }];
    let req = CompletionRequest::new(
        "claude-3-5-sonnet-20241022",
        vec![
            user_message("find TODOs"),
            assistant,
            Message::tool(SessionId::new(), "call_1", "3 matches found", false),
        ],
    );
    let body = provider.build_request_body(&req);

    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);

    // User message stays a plain string.
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"], "find TODOs");

    // Assistant message becomes content blocks: text then tool_use.
    assert_eq!(messages[1]["role"], "assistant");
    let blocks = messages[1]["content"].as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["type"], "text");
    assert_eq!(blocks[0]["text"], "I'll run grep for you.");
    assert_eq!(blocks[1]["type"], "tool_use");
    assert_eq!(blocks[1]["id"], "call_1");
    assert_eq!(blocks[1]["name"], "grep");
    assert_eq!(blocks[1]["input"], json!({"query": "TODO", "path": "/src"}));

    // Tool result becomes a user message with text + tool_result blocks.
    assert_eq!(messages[2]["role"], "user");
    let result_blocks = messages[2]["content"].as_array().unwrap();
    assert_eq!(result_blocks.len(), 2);
    assert_eq!(result_blocks[0]["type"], "text");
    assert_eq!(result_blocks[0]["text"], "3 matches found");
    assert_eq!(result_blocks[1]["type"], "tool_result");
    assert_eq!(result_blocks[1]["tool_use_id"], "call_1");
    assert_eq!(result_blocks[1]["content"], "3 matches found");
    // `is_error` is omitted when false (Anthropic defaults to false).
    assert!(result_blocks[1].get("is_error").is_none());
}

#[test]
fn request_serializes_tool_error_flag() {
    let provider = test_provider();
    let req = CompletionRequest::new(
        "claude-3-5-sonnet-20241022",
        vec![Message::tool(
            SessionId::new(),
            "call_2",
            "command failed",
            true,
        )],
    );
    let body = provider.build_request_body(&req);

    let blocks = body["messages"][0]["content"].as_array().unwrap();
    let result_block = blocks
        .iter()
        .find(|b| b["type"] == "tool_result")
        .expect("tool_result block must exist");
    assert_eq!(result_block["tool_use_id"], "call_2");
    assert_eq!(result_block["is_error"], true);
}

#[test]
fn request_serializes_tools_with_input_schema() {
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
    let req =
        CompletionRequest::new("claude-3-5-sonnet-20241022", vec![]).with_tools(vec![tool.clone()]);
    let body = provider.build_request_body(&req);

    let tools = body["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "grep");
    assert_eq!(tools[0]["description"], "search file contents");
    assert_eq!(tools[0]["input_schema"], tool.parameters);
}

#[test]
fn request_serializes_thinking_mode() {
    let provider = test_provider();
    let req = CompletionRequest::new("claude-3-7-sonnet", vec![]).with_thinking(ThinkingConfig {
        budget_tokens: Some(1024),
        effort: None,
    });
    let body = provider.build_request_body(&req);

    assert_eq!(
        body["thinking"],
        json!({"type": "enabled", "budget_tokens": 1024})
    );
    // max_tokens must be present and exceed the budget (default: budget + 4096).
    assert_eq!(body["max_tokens"], 1024 + 4096);
}

#[test]
fn request_thinking_keeps_larger_user_max_tokens() {
    let provider = test_provider();
    let req = CompletionRequest::new("claude-3-7-sonnet", vec![])
        .with_max_tokens(20_000)
        .with_thinking(ThinkingConfig {
            budget_tokens: Some(1024),
            effort: None,
        });
    let body = provider.build_request_body(&req);
    assert_eq!(body["max_tokens"], 20_000);
}

#[test]
fn request_thinking_without_budget_omits_thinking_block() {
    let provider = test_provider();
    let req = CompletionRequest::new("claude-3-5-sonnet-20241022", vec![]).with_thinking(
        ThinkingConfig {
            budget_tokens: None,
            effort: None,
        },
    );
    let body = provider.build_request_body(&req);
    let obj = body.as_object().unwrap();
    assert!(!obj.contains_key("thinking"));
    assert!(!obj.contains_key("max_tokens"));
}

// ---------------------------------------------------------------------------
// SSE parsing
// ---------------------------------------------------------------------------

#[test]
fn parse_message_start_emits_input_usage() {
    let data = r#"{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"model":"claude-3-5-sonnet-20241022","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":42,"cache_creation_input_tokens":3,"cache_read_input_tokens":9}}}"#;
    let chunks = parse_anthropic_sse("message_start", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::Usage(u) = &chunks[0] else {
        panic!("expected a Usage chunk");
    };
    assert_eq!(u.input_tokens, 54);
    assert_eq!(u.output_tokens, 0);
    assert_eq!(u.cache_write_tokens, 3);
    assert_eq!(u.cache_read_tokens, 9);
}

#[test]
fn parse_message_start_accepts_legacy_top_level_usage() {
    let data = r#"{"type":"message_start","usage":{"input_tokens":42}}"#;
    let chunks = parse_anthropic_sse("message_start", data).expect("must parse");
    assert_eq!(
        chunks,
        vec![StreamChunk::Usage(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 42,
            ..Default::default()
        })]
    );
}

#[test]
fn parse_content_block_start_tool_use() {
    let data = r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_abc123","name":"grep","input":{}}}"#;
    let chunks = parse_anthropic_sse("content_block_start", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::ToolCall(d) = &chunks[0] else {
        panic!("expected a ToolCall chunk");
    };
    assert_eq!(d.index, 2);
    assert_eq!(d.id.as_deref(), Some("toolu_abc123"));
    assert_eq!(d.name.as_deref(), Some("grep"));
    assert_eq!(d.arguments_delta, "");
}

#[test]
fn parse_content_block_start_ignores_non_tool_use() {
    let data =
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;
    let chunks = parse_anthropic_sse("content_block_start", data).expect("must parse");
    assert!(chunks.is_empty());
}

#[test]
fn parse_content_block_delta_thinking() {
    let data = r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"The user wants to find TODOs."}}"#;
    let chunks = parse_anthropic_sse("content_block_delta", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::Thinking(t) = &chunks[0] else {
        panic!("expected a Thinking chunk");
    };
    assert_eq!(t, "The user wants to find TODOs.");
}

#[test]
fn parse_content_block_delta_text() {
    let data = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Here are the matches."}}"#;
    let chunks = parse_anthropic_sse("content_block_delta", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::Content(t) = &chunks[0] else {
        panic!("expected a Content chunk");
    };
    assert_eq!(t, "Here are the matches.");
}

#[test]
fn parse_content_block_delta_input_json() {
    let data = r###"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"TODO\"}"}}"###;
    let chunks = parse_anthropic_sse("content_block_delta", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::ToolCall(d) = &chunks[0] else {
        panic!("expected a ToolCall chunk");
    };
    assert_eq!(d.index, 0);
    assert!(d.id.is_none());
    assert!(d.name.is_none());
    assert_eq!(d.arguments_delta, r#"{"query":"TODO"}"#);
}

#[test]
fn parse_message_delta_emits_output_usage() {
    let data = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":128}}"#;
    let chunks = parse_anthropic_sse("message_delta", data).expect("must parse");
    assert_eq!(chunks.len(), 1);
    let StreamChunk::Usage(u) = &chunks[0] else {
        panic!("expected a Usage chunk");
    };
    assert_eq!(u.output_tokens, 128);
    assert_eq!(u.input_tokens, 0);
}

#[test]
fn parse_message_stop_emits_done() {
    let chunks =
        parse_anthropic_sse("message_stop", r#"{"type":"message_stop"}"#).expect("must parse");
    assert_eq!(chunks, vec![StreamChunk::Done(None)]);
    assert!(chunks[0].is_done());
}

#[test]
fn parse_error_event_returns_api_error() {
    let data =
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid API key"}}"#;
    let err = parse_anthropic_sse("error", data).expect_err("error event must fail");
    assert!(
        matches!(err, ProviderError::ApiError { status: 0, message } if message == "invalid API key")
    );
}

#[test]
fn parse_empty_data_yields_no_events() {
    let chunks = parse_anthropic_sse("message_delta", "").expect("must parse");
    assert!(chunks.is_empty());
}

#[test]
fn parse_unknown_event_is_ignored() {
    let chunks = parse_anthropic_sse("ping", "{}").expect("must parse");
    assert!(chunks.is_empty());
}

// ---------------------------------------------------------------------------
// HTTP error mapping
// ---------------------------------------------------------------------------

#[test]
fn error_response_maps_401_to_authentication() {
    let provider = test_provider();
    let body =
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid API key"}}"#;
    let err = provider.handle_error_response(reqwest::StatusCode::UNAUTHORIZED, body);
    assert!(matches!(err, ProviderError::Authentication(msg) if msg == "invalid API key"));
}

#[test]
fn error_response_maps_429_to_rate_limit() {
    let provider = test_provider();
    let body =
        r#"{"type":"error","error":{"type":"rate_limit_error","message":"rate limit reached"}}"#;
    let err = provider.handle_error_response(reqwest::StatusCode::TOO_MANY_REQUESTS, body);
    assert!(matches!(err, ProviderError::RateLimit(msg) if msg == "rate limit reached"));
}

#[test]
fn error_response_maps_other_status_to_api_error() {
    let provider = test_provider();
    let body = "overloaded";
    let err = provider.handle_error_response(reqwest::StatusCode::INTERNAL_SERVER_ERROR, body);
    assert!(
        matches!(err, ProviderError::ApiError { status, message } if status == 500 && message == "overloaded")
    );
}

#[test]
fn error_response_extracts_message_from_non_json_body() {
    let provider = test_provider();
    let err = provider.handle_error_response(reqwest::StatusCode::BAD_REQUEST, "bad request");
    assert!(
        matches!(err, ProviderError::ApiError { status: 400, message } if message == "bad request")
    );
}

// ---------------------------------------------------------------------------
// Deterministic mock streaming test (no network)
// ---------------------------------------------------------------------------

#[test]
fn mock_sse_stream_full_conversation() {
    // Simulates the sequence of SSE events Anthropic would emit for one turn.
    let events = [
        (
            "message_start",
            r#"{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":""}],"model":"claude-3-5-sonnet-20241022","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":50,"cache_creation_input_tokens":3,"cache_read_input_tokens":10}}}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"grep","input":{}}}"#,
        ),
        (
            "content_block_delta",
            r###"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"TODO\"}"}}"###,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Scanning for TODOs."}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"I found 3 TODOs."}}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":24}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ];

    let mut chunks = Vec::new();
    for (event_type, data) in events {
        let parsed = parse_anthropic_sse(event_type, data).expect("SSE event must parse");
        chunks.extend(parsed);
    }

    assert_eq!(
        chunks,
        vec![
            StreamChunk::Usage(TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 63,
                output_tokens: 0,
                reasoning_tokens: 0,
                cache_read_tokens: 10,
                cache_write_tokens: 3,
                ..Default::default()
            }),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("toolu_1".to_string()),
                name: Some("grep".to_string()),
                arguments_delta: String::new(),
            }),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: None,
                name: None,
                arguments_delta: r#"{"query":"TODO"}"#.to_string(),
            }),
            StreamChunk::Thinking("Scanning for TODOs.".to_string()),
            StreamChunk::Content("I found 3 TODOs.".to_string()),
            StreamChunk::Usage(TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 0,
                output_tokens: 24,
                reasoning_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                ..Default::default()
            }),
            StreamChunk::Done(None),
        ]
    );
    assert!(chunks.last().unwrap().is_done());

    let mut accumulator = StreamAccumulator::new(SessionId::new());
    for chunk in chunks {
        accumulator
            .process_chunk(chunk)
            .expect("mock stream chunk should accumulate");
    }
    assert_eq!(
        accumulator.into_message().token_usage,
        Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 63,
            output_tokens: 24,
            reasoning_tokens: 0,
            cache_read_tokens: 10,
            cache_write_tokens: 3,
            context_tokens: Some(63),
            context_window: None,
        })
    );
}

#[test]
fn parse_message_delta_reports_a_length_stop() {
    let data = r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":9}}"#;
    let chunks = parse_anthropic_sse("message_delta", data).expect("must parse");
    assert_eq!(chunks.len(), 2);
    assert!(chunks[1].is_truncation());
}
