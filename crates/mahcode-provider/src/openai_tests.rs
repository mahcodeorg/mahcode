//! Unit tests for the OpenAI-compatible chat completions provider.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `openai.rs`.

use reqwest::StatusCode;
use serde_json::json;

use super::error::parse_error_response;
use super::openai::parse_chat_completion_chunk;
use super::*;

use mahcode_core::{Message, SessionId, TokenUsage, ToolCall, ToolDefinition};

// ---------------------------------------------------------------------------
// OpenAiConfig
// ---------------------------------------------------------------------------

#[test]
fn config_defaults() {
    let config = OpenAiConfig::new("sk-test-123".to_string());
    assert_eq!(config.api_key, "sk-test-123");
    assert_eq!(config.base_url, "https://api.openai.com/v1");
    assert_eq!(config.organization, None);
}

#[test]
fn config_with_base_url() {
    let config =
        OpenAiConfig::new("sk-test-123".to_string()).with_base_url("http://localhost:9000/v1");
    assert_eq!(config.base_url, "http://localhost:9000/v1");
}

#[test]
fn config_with_organization() {
    let config = OpenAiConfig::new("sk-test-123".to_string()).with_organization("org-mahcode-99");
    assert_eq!(config.organization.as_deref(), Some("org-mahcode-99"));
}

// ---------------------------------------------------------------------------
// Provider construction
// ---------------------------------------------------------------------------

#[test]
fn provider_name_is_openai() {
    let config = OpenAiConfig::new("sk-test".to_string());
    let provider = OpenAiProvider::new(config);
    assert_eq!(provider.provider_name(), "openai");
}

#[test]
fn provider_with_client_stores_client() {
    let config = OpenAiConfig::new("sk-test".to_string());
    let client = reqwest::Client::new();
    let provider = OpenAiProvider::with_client(config.clone(), client);
    // Both constructors hold the same config values.
    assert_eq!(OpenAiProvider::new(config).provider_name(), "openai");
    let _ = provider;
}

// ---------------------------------------------------------------------------
// OpenCode session identity headers
// ---------------------------------------------------------------------------

#[test]
fn opencode_compatibility_configures_identity_and_session_headers() {
    let config = OpenAiConfig::new("sk-test".to_string()).with_opencode_compatibility();
    assert_eq!(
        config.request_headers.get("x-opencode-client"),
        Some(&"mahcode".to_string())
    );
    assert_eq!(
        config.inference_session_id_headers,
        vec!["x-opencode-session".to_string()]
    );
}

#[test]
fn default_openai_config_does_not_enable_opencode_headers() {
    let config = OpenAiConfig::new("sk-test");
    assert!(!config.request_headers.contains_key("x-opencode-client"));
    assert!(config.inference_session_id_headers.is_empty());
}

#[tokio::test]
async fn request_emits_opencode_headers_only_when_compatibility_is_enabled() {
    async fn capture_request_headers(config: OpenAiConfig, session_id: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            String::from_utf8_lossy(&request).to_ascii_lowercase()
        });

        let provider = OpenAiProvider::new(config.with_base_url(format!("http://{address}/v1")));
        let request = CompletionRequest::new("model", vec![user_message("hello")])
            .with_inference_session_id(session_id);
        let _stream = provider.stream(&request).await.unwrap();
        server.await.unwrap()
    }

    let session_id = "ses_0123456789abcdefghijklmn";
    let opencode_request = capture_request_headers(
        OpenAiConfig::new("public").with_opencode_compatibility(),
        session_id,
    )
    .await;
    assert!(opencode_request.contains("x-opencode-client: mahcode\r\n"));
    assert!(opencode_request.contains(&format!("x-opencode-session: {session_id}\r\n")));

    let ordinary_request = capture_request_headers(OpenAiConfig::new("sk-test"), session_id).await;
    assert!(!ordinary_request.contains("x-opencode-client:"));
    assert!(!ordinary_request.contains("x-opencode-session:"));
}

#[test]
fn test_find_image_files_with_spaces() {
    let home = std::env::home_dir().expect("home dir");
    let drops = home.join(".mothership/drops");
    let created_root = (!home.join(".mothership").exists()).then(|| home.join(".mothership"));
    let created_drops = !drops.exists();
    std::fs::create_dir_all(&drops).unwrap();
    let name = format!("Screenshot 2026-11-06 at 15.15.13 {}.png", std::process::id());
    let p = drops.join(&name);
    std::fs::write(&p, b"fake png").unwrap();

    let text = format!("~/.mothership/drops/{name} can you tell me what's int he imahe");
    let found = crate::openai::find_image_files_in_text(&text);

    let _ = std::fs::remove_file(&p);
    if let Some(root) = created_root {
        let _ = std::fs::remove_dir_all(root);
    } else if created_drops {
        let _ = std::fs::remove_dir(&drops);
    }
    assert_eq!(found, [p]);
}

#[test]
fn test_find_image_files_glued_to_text() {
    let p = std::env::temp_dir().join(format!("test_openai_glued_{}.png", std::process::id()));
    let _ = std::fs::write(&p, b"fake png");
    let text = format!("someText[{}]trailingText", p.display());
    let found = crate::openai::find_image_files_in_text(&text);
    let _ = std::fs::remove_file(&p);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0], p);
}

#[test]
fn historical_images_are_pruned_on_follow_up_turns() {
    let p = std::env::temp_dir().join(format!("test_history_img_{}.png", std::process::id()));
    let _ = std::fs::write(&p, b"fake png");
    let provider = test_provider();

    let session_id = SessionId::new();
    let msg1 = Message::user(session_id, format!("Look at {}", p.display()));
    let msg2 = Message::assistant(session_id, "I see the image.");
    let msg3 = Message::user(session_id, "What color is it?");

    let req = CompletionRequest::new("test-model", vec![msg1, msg2, msg3]);
    let body = provider.build_request_body(&req);
    let messages = body.get("messages").and_then(|m| m.as_array()).unwrap();

    // msg1 (historical user turn) must be simple text, NOT an array of parts with image_url!
    assert!(messages[0].get("content").unwrap().is_string());
    assert_eq!(
        messages[0].get("content").unwrap().as_str().unwrap(),
        &format!("Look at {}", p.display())
    );

    let _ = std::fs::remove_file(&p);
}

// ---------------------------------------------------------------------------
// Request serialization
// ---------------------------------------------------------------------------

fn test_provider() -> OpenAiProvider {
    OpenAiProvider::new(OpenAiConfig::new("sk-test".to_string()))
}
fn user_message(content: &'static str) -> Message {
    Message::user(SessionId::new(), content)
}

#[test]
fn request_serializes_messages() {
    let provider = test_provider();
    let req = CompletionRequest::new(
        "gpt-4o",
        vec![
            user_message("hello"),
            Message::system(SessionId::new(), "you are helpful"),
        ],
    );
    let body = provider.build_request_body(&req);

    assert_eq!(body["model"], "gpt-4o");
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"], json!({"include_usage": true}));
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "hello");
    assert_eq!(body["messages"][1]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "you are helpful");
}

#[test]
fn request_serializes_tools() {
    let provider = test_provider();
    let tool = ToolDefinition {
        name: "read".to_string(),
        description: "read a file".to_string(),
        parameters: json!({"type": "object", "properties": {}}),
    };
    let req = CompletionRequest::new("gpt-4o", vec![]).with_tools(vec![tool.clone()]);
    let body = provider.build_request_body(&req);

    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "read");
    assert_eq!(body["tools"][0]["function"]["description"], "read a file");
    assert_eq!(
        body["tools"][0]["function"]["parameters"],
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn request_serializes_temperature_and_max_tokens() {
    let provider = test_provider();
    let req = CompletionRequest::new("gpt-4o", vec![])
        .with_temperature(0.7)
        .with_max_tokens(1024);
    let body = provider.build_request_body(&req);

    let temp = body["temperature"]
        .as_f64()
        .expect("temperature must be a number");
    assert!(
        (temp - 0.7).abs() < 0.001,
        "temperature should be ~0.7, got {temp}"
    );
    assert_eq!(body["max_tokens"], 1024);
}

#[test]
fn request_serializes_thinking_as_reasoning_effort() {
    let provider = test_provider();

    let low = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_budget(1024));
    assert_eq!(provider.build_request_body(&low)["reasoning_effort"], "low");

    let medium = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_budget(4096));
    assert_eq!(
        provider.build_request_body(&medium)["reasoning_effort"],
        "medium"
    );

    let high = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_budget(20_000));
    assert_eq!(
        provider.build_request_body(&high)["reasoning_effort"],
        "high"
    );

    // Named reasoning effort
    let effort_low = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_effort("low"));
    assert_eq!(provider.build_request_body(&effort_low)["reasoning_effort"], "low");

    let effort_med = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_effort("medium"));
    assert_eq!(provider.build_request_body(&effort_med)["reasoning_effort"], "medium");

    let effort_high = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_effort("high"));
    assert_eq!(provider.build_request_body(&effort_high)["reasoning_effort"], "high");

    let effort_xhigh = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_effort("xhigh"));
    assert_eq!(provider.build_request_body(&effort_xhigh)["reasoning_effort"], "high");

    let effort_max = CompletionRequest::new("o1", vec![])
        .with_thinking(ThinkingConfig::for_effort("max"));
    assert_eq!(provider.build_request_body(&effort_max)["reasoning_effort"], "high");
}

#[test]
fn request_serializes_tool_message_with_call_id() {
    let provider = test_provider();
    let req = CompletionRequest::new(
        "gpt-4o",
        vec![Message::tool(
            SessionId::new(),
            "call_123",
            "tool result",
            false,
        )],
    );
    let body = provider.build_request_body(&req);

    assert_eq!(body["messages"][0]["role"], "tool");
    assert_eq!(body["messages"][0]["tool_call_id"], "call_123");
    assert_eq!(body["messages"][0]["content"], "tool result");
}

#[test]
fn request_serializes_assistant_tool_calls() {
    let provider = test_provider();
    let mut message = Message::assistant(SessionId::new(), "I'll run grep for you");
    message.tool_calls.push(ToolCall {
        id: "call_grep_1".to_string(),
        name: "grep".to_string(),
        arguments: json!({"path": "/src"}),
    });
    let req = CompletionRequest::new("gpt-4o", vec![message]);
    let body = provider.build_request_body(&req);

    assert_eq!(body["messages"][0]["role"], "assistant");
    assert_eq!(body["messages"][0]["content"], "I'll run grep for you");
    assert_eq!(body["messages"][0]["tool_calls"][0]["id"], "call_grep_1");
    assert_eq!(body["messages"][0]["tool_calls"][0]["type"], "function");
    assert_eq!(
        body["messages"][0]["tool_calls"][0]["function"]["name"],
        "grep"
    );
    assert_eq!(
        body["messages"][0]["tool_calls"][0]["function"]["arguments"],
        r#"{"path":"/src"}"#
    );
}

// ---------------------------------------------------------------------------
// SSE chunk parsing
// ---------------------------------------------------------------------------

#[test]
fn parse_done_chunk() {
    let events = parse_chat_completion_chunk("[DONE]");
    assert_eq!(events.len(), 1);
    assert!(matches!(events[0], Ok(StreamChunk::Done(None))));
    assert!(events[0].as_ref().unwrap().is_done());
}

#[test]
fn parse_empty_data_yields_no_events() {
    let events = parse_chat_completion_chunk("");
    assert!(events.is_empty());
}

#[test]
fn parse_reasoning_content_chunk() {
    let data = r#"{"choices":[{"delta":{"reasoning_content":"Let me think"}}]}"#;
    let events = parse_chat_completion_chunk(data);
    assert_eq!(events.len(), 1);
    let Ok(StreamChunk::Thinking(t)) = &events[0] else {
        panic!("expected a Thinking chunk");
    };
    assert_eq!(t, "Let me think");
}

#[test]
fn parse_reasoning_alias_and_ignores_empty_content_strings() {
    let data = r#"{"choices":[{"delta":{"role":"assistant","content":"","reasoning":"Thinking via alias"}}]}"#;
    let events = parse_chat_completion_chunk(data);
    assert_eq!(events.len(), 1);
    let Ok(StreamChunk::Thinking(t)) = &events[0] else {
        panic!("expected only a Thinking chunk when content is empty");
    };
    assert_eq!(t, "Thinking via alias");
}

#[test]
fn parse_content_chunk() {
    let data = r#"{"choices":[{"delta":{"content":"hello"}}]}"#;
    let events = parse_chat_completion_chunk(data);
    assert_eq!(events.len(), 1);
    let Ok(StreamChunk::Content(t)) = &events[0] else {
        panic!("expected a Content chunk");
    };
    assert_eq!(t, "hello");
}

#[test]
fn parse_tool_call_deltas_across_chunks() {
    let data1 = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"grep","arguments":"{"}}]}}]}"#;
    let events1 = parse_chat_completion_chunk(data1);
    assert_eq!(events1.len(), 1);
    let Ok(StreamChunk::ToolCall(d)) = &events1[0] else {
        panic!("expected a ToolCall chunk");
    };
    assert_eq!(d.index, 0);
    assert_eq!(d.id.as_deref(), Some("call_1"));
    assert_eq!(d.name.as_deref(), Some("grep"));
    assert_eq!(d.arguments_delta, "{");

    // A later chunk carries only the arguments fragment for the same call index.
    let data2 =
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"path"}}]}}]}"#;
    let events2 = parse_chat_completion_chunk(data2);
    assert_eq!(events2.len(), 1);
    let Ok(StreamChunk::ToolCall(d)) = &events2[0] else {
        panic!("expected a ToolCall chunk");
    };
    assert_eq!(d.index, 0);
    assert!(d.id.is_none());
    assert!(d.name.is_none());
    assert_eq!(d.arguments_delta, "path");
}

#[test]
fn parse_usage_chunk() {
    let data =
        r#"{"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":50,"total_tokens":150}}"#;
    let events = parse_chat_completion_chunk(data);
    assert_eq!(events.len(), 1);
    let Ok(StreamChunk::Usage(u)) = &events[0] else {
        panic!("expected a Usage chunk");
    };
    assert_eq!(u.input_tokens, 100);
    assert_eq!(u.output_tokens, 50);
    assert_eq!(u.total(), 150);
}

#[test]
fn parse_usage_chunk_reads_details_and_opencode_billing() {
    // Mirrors the live OpenCode Go terminal usage chunk.
    let data = r#"{"choices":[],"usage":{"prompt_tokens":13,"completion_tokens":20,"total_tokens":33,"prompt_tokens_details":{"cached_tokens":5},"completion_tokens_details":{"reasoning_tokens":20},"cost":0,"opencode":{"billing_source":"go","list_cost":0.00001195,"allowance":0.00001195,"tokens":{"input":13,"output":20,"reasoning":20,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0}}}}"#;
    let events = parse_chat_completion_chunk(data);
    assert_eq!(events.len(), 1);
    let Ok(StreamChunk::Usage(u)) = &events[0] else {
        panic!("expected a Usage chunk");
    };
    assert_eq!(u.input_tokens, 13);
    assert_eq!(u.output_tokens, 20);
    assert_eq!(u.reasoning_tokens, 20);
    assert_eq!(u.cache_read_tokens, 5);
    assert_eq!(u.cost_nanos, 11_950);
    assert_eq!(u.list_cost_nanos, 11_950);
    assert_eq!(u.total(), 33, "total() must ignore cost fields");
}

#[test]
fn parse_usage_chunk_without_details_defaults_to_zero() {
    let data = r#"{"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3}}"#;
    let events = parse_chat_completion_chunk(data);
    let Ok(StreamChunk::Usage(u)) = &events[0] else {
        panic!("expected a Usage chunk");
    };
    assert_eq!(
        *u,
        TokenUsage {
            input_tokens: 7,
            output_tokens: 3,
            ..TokenUsage::default()
        }
    );
}

#[test]
fn dollars_convert_to_nanos() {
    use crate::openai::nanos;
    assert_eq!(nanos(0.00001195), 11_950);
    assert_eq!(nanos(1.2), 1_200_000_000);
    assert_eq!(nanos(0.0), 0);
    assert_eq!(nanos(f64::NAN), 0);
    assert_eq!(nanos(-1.0), 0);
}

#[test]
fn parse_malformed_json_returns_error() {
    let events = parse_chat_completion_chunk("{not valid json");
    assert_eq!(events.len(), 1);
    let Err(ProviderError::Json(_)) = &events[0] else {
        panic!("expected a JSON error");
    };
}

// ---------------------------------------------------------------------------
// API error mapping
// ---------------------------------------------------------------------------

#[test]
fn error_response_maps_401_to_authentication() {
    let provider = test_provider();
    let body =
        r#"{"error":{"message":"Invalid API key","type":"invalid_request_error","code":401}}"#;
    let err = provider.handle_error_response(StatusCode::UNAUTHORIZED, body);
    assert!(matches!(err, ProviderError::Authentication(msg) if msg == "Invalid API key"));
}

#[test]
fn error_response_maps_429_to_rate_limit() {
    let provider = test_provider();
    let body = r#"{"error":{"message":"Rate limit reached","type":"rate_limit_error"}}"#;
    let err = provider.handle_error_response(StatusCode::TOO_MANY_REQUESTS, body);
    assert!(matches!(err, ProviderError::RateLimit(msg) if msg == "Rate limit reached"));
}

#[test]
fn error_response_maps_other_status_to_api_error() {
    let provider = test_provider();
    let body = "something went wrong";
    let err = provider.handle_error_response(StatusCode::INTERNAL_SERVER_ERROR, body);
    assert!(
        matches!(err, ProviderError::ApiError { status, message } if status == 500
        && message == "something went wrong")
    );
}

#[test]
fn error_response_falls_back_to_raw_body() {
    let err = parse_error_response(StatusCode::INTERNAL_SERVER_ERROR, b"not json at all");
    assert!(
        matches!(err, ProviderError::ApiError { status, message } if status == 500
        && message == "not json at all")
    );
}

// ---------------------------------------------------------------------------
// End-to-end mock stream processing (deterministic, no network)
// ---------------------------------------------------------------------------

#[test]
fn mock_stream_processing_full_conversation() {
    // Each entry simulates the `data` field yielded by the SSE parser.
    let chunks = [
        r#"{"choices":[{"delta":{"reasoning_content":"I need to "}}]}"#,
        r#"{"choices":[{"delta":{"reasoning_content":"use grep"}}]}"#,
        r#"{"choices":[{"delta":{"content":"Here are the results"}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"grep","arguments":"{"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"/src"}}]}}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":40,"completion_tokens":12,"total_tokens":52}}"#,
        "[DONE]",
    ];

    let mut events = Vec::new();
    for chunk in chunks {
        for event in parse_chat_completion_chunk(chunk) {
            events.push(event.expect("chunk must parse"));
        }
    }

    assert_eq!(
        events,
        vec![
            StreamChunk::Thinking("I need to ".to_string()),
            StreamChunk::Thinking("use grep".to_string()),
            StreamChunk::Content("Here are the results".to_string()),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some("call_1".to_string()),
                name: Some("grep".to_string()),
                arguments_delta: "{".to_string(),
            }),
            StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: None,
                name: None,
                arguments_delta: "/src".to_string(),
            }),
            StreamChunk::Usage(TokenUsage {
                input_tokens: 40,
                output_tokens: 12,
                reasoning_tokens: 0,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                cost_nanos: 0,
                list_cost_nanos: 0,
                ..Default::default()
            }),
            StreamChunk::Done(None),
        ]
    );
    assert!(events.last().unwrap().is_done());
}

#[test]
fn kilo_request_omits_authorization_without_key_and_sends_bearer_with_key() {
    let req = CompletionRequest::new("nvidia/nemotron-3-ultra-550b-a55b:free", vec![]);

    let keyless = OpenAiProvider::new(
        OpenAiConfig::new("").with_base_url(crate::model_catalog::KILO_GATEWAY_BASE_URL),
    );
    let built_keyless = keyless.build_http_request(&req).expect("build keyless request");
    assert!(
        built_keyless
            .headers()
            .get(reqwest::header::AUTHORIZATION)
            .is_none(),
        "keyless Kilo request must not send Authorization header"
    );

    let keyed = OpenAiProvider::new(
        OpenAiConfig::new("kilo-secret-key")
            .with_base_url(crate::model_catalog::KILO_GATEWAY_BASE_URL),
    );
    let built_keyed = keyed.build_http_request(&req).expect("build keyed request");
    assert_eq!(
        built_keyed
            .headers()
            .get(reqwest::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()),
        Some("Bearer kilo-secret-key")
    );
}

#[test]
fn kilo_reasoning_field_parses_as_thinking_chunk() {
    let chunk = r#"{"choices":[{"delta":{"reasoning":"pondering","content":"42"}}]}"#;
    let events: Vec<_> = parse_chat_completion_chunk(chunk)
        .into_iter()
        .map(|r| r.expect("chunk parses"))
        .collect();
    assert_eq!(
        events,
        vec![
            StreamChunk::Thinking("pondering".to_string()),
            StreamChunk::Content("42".to_string()),
        ]
    );
}

#[test]
fn chunk_with_both_reasoning_keys_parses_once() {
    use crate::types::StreamChunk;
    let thinking = |data: &str| -> Vec<String> {
        parse_chat_completion_chunk(data)
            .into_iter()
            .filter_map(|r| match r.expect("chunk parses") {
                StreamChunk::Thinking(t) => Some(t),
                _ => None,
            })
            .collect()
    };
    let both = r#"{"choices":[{"delta":{"reasoning_content":"think","reasoning":"think"}}]}"#;
    assert_eq!(thinking(both), ["think"]);
    let alias_only = r#"{"choices":[{"delta":{"reasoning":"why"}}]}"#;
    assert_eq!(thinking(alias_only), ["why"]);
    let null_primary = r#"{"choices":[{"delta":{"reasoning_content":null,"reasoning":"r"}}]}"#;
    assert_eq!(thinking(null_primary), ["r"]);
}

#[test]
fn a_length_finish_reason_is_reported_and_a_normal_stop_is_not() {
    let cut = parse_chat_completion_chunk(
        r#"{"choices":[{"delta":{"content":"ab"},"finish_reason":"length"}]}"#,
    );
    assert_eq!(cut.len(), 2);
    assert!(cut[1].as_ref().expect("chunk").is_truncation());
    let done = parse_chat_completion_chunk(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#);
    assert!(done.is_empty());
}

#[test]
fn tool_calls_without_an_index_stay_separate_calls() {
    let mut accumulator = crate::accumulator::StreamAccumulator::new(mahcode_core::SessionId::new());
    for data in [
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"a","function":{"name":"read","arguments":"{\"path\":"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"\"x\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"b","function":{"name":"glob","arguments":"{}"}}]}}]}"#,
    ] {
        for event in parse_chat_completion_chunk(data) {
            accumulator.process_chunk(event.unwrap()).unwrap();
        }
    }
    let calls = accumulator.into_message().tool_calls;
    let seen: Vec<(&str, String)> =
        calls.iter().map(|c| (c.name.as_str(), c.arguments.to_string())).collect();
    assert_eq!(seen, [("read", r#"{"path":"x"}"#.to_string()), ("glob", "{}".to_string())]);
}
