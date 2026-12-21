//! Unit tests for the provider request/response types.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `types.rs`.

use serde_json::json;

use super::*;

use mahcode_core::{Message, Role, SessionId, TokenUsage};

// ---------------------------------------------------------------------------
// ThinkingConfig
// ---------------------------------------------------------------------------

#[test]
fn thinking_config_default_budget_is_none() {
    let config = ThinkingConfig {
        budget_tokens: None,
        effort: None,
    };
    assert_eq!(config.budget_tokens, None);
    assert_eq!(config.effort, None);
}

#[test]
fn thinking_config_serializes_as_expected() {
    let config = ThinkingConfig {
        budget_tokens: Some(2048),
        effort: None,
    };
    let serialized = serde_json::to_value(&config).expect("must serialize");
    assert_eq!(serialized, json!({"budget_tokens": 2048}));

    let effort_config = ThinkingConfig::for_effort("high");
    let serialized_effort = serde_json::to_value(&effort_config).expect("must serialize");
    assert_eq!(serialized_effort, json!({"effort": "high"}));
}

#[test]
fn thinking_config_deserializes_as_expected() {
    let deserialized: ThinkingConfig =
        serde_json::from_value(json!({"budget_tokens": 1024})).expect("must deserialize");
    assert_eq!(deserialized.budget_tokens, Some(1024));
    assert_eq!(deserialized.effort, None);

    let with_effort: ThinkingConfig =
        serde_json::from_value(json!({"effort": "max"})).expect("must deserialize");
    assert_eq!(with_effort.effort.as_deref(), Some("max"));
    assert_eq!(with_effort.budget_tokens, None);

    let absent: ThinkingConfig = serde_json::from_value(json!({})).expect("must deserialize");
    assert_eq!(absent.budget_tokens, None);
    assert_eq!(absent.effort, None);
}

// ---------------------------------------------------------------------------
// CompletionRequest building
// ---------------------------------------------------------------------------

fn test_message(role: Role, content: &'static str) -> Message {
    match role {
        Role::User => Message::user(SessionId::new(), content),
        Role::Assistant => Message::assistant(SessionId::new(), content),
        Role::System => Message::system(SessionId::new(), content),
        Role::Tool => Message::tool(SessionId::new(), "call_1", content, false),
    }
}

#[test]
fn request_new_sets_model_and_messages() {
    let messages = vec![test_message(Role::User, "hello")];
    let req = CompletionRequest::new("claude-3-5-sonnet", messages.clone());

    assert_eq!(req.model, "claude-3-5-sonnet");
    assert_eq!(req.messages, messages);
    assert!(req.tools.is_empty());
    assert_eq!(req.temperature, None);
    assert_eq!(req.max_tokens, None);
    assert_eq!(req.thinking, None);
}

#[test]
fn request_with_tools() {
    let tool = mahcode_core::ToolDefinition {
        name: "read".to_string(),
        description: "read a file".to_string(),
        parameters: json!({"type": "object"}),
    };
    let req = CompletionRequest::new("model", Vec::new()).with_tools(vec![tool.clone()]);

    assert_eq!(req.tools, vec![tool]);
}

#[test]
fn request_with_temperature() {
    let req = CompletionRequest::new("model", Vec::new()).with_temperature(0.7);
    assert_eq!(req.temperature, Some(0.7));
}

#[test]
fn request_with_max_tokens() {
    let req = CompletionRequest::new("model", Vec::new()).with_max_tokens(4096);
    assert_eq!(req.max_tokens, Some(4096));
}

#[test]
fn request_with_thinking() {
    let req = CompletionRequest::new("model", Vec::new()).with_thinking(ThinkingConfig {
        budget_tokens: Some(4096),
        effort: None,
    });
    assert_eq!(
        req.thinking,
        Some(ThinkingConfig {
            budget_tokens: Some(4096),
            effort: None,
        })
    );
}

#[test]
fn request_builder_chain() {
    let req = CompletionRequest::new("model", Vec::new())
        .with_temperature(0.2)
        .with_max_tokens(1024)
        .with_thinking(ThinkingConfig {
            budget_tokens: Some(512),
            effort: None,
        });

    assert_eq!(req.temperature, Some(0.2));
    assert_eq!(req.max_tokens, Some(1024));
    assert_eq!(req.thinking.unwrap().budget_tokens, Some(512));
}

// ---------------------------------------------------------------------------
// CompletionRequest serialization
// ---------------------------------------------------------------------------

#[test]
fn request_serializes_with_all_fields() {
    let req = CompletionRequest::new("model", vec![test_message(Role::User, "hi")])
        .with_temperature(0.5)
        .with_max_tokens(256)
        .with_thinking(ThinkingConfig {
            budget_tokens: Some(128),
            effort: None,
        });

    let value = serde_json::to_value(&req).expect("must serialize");
    assert_eq!(value["model"], "model");
    assert_eq!(value["temperature"], 0.5);
    assert_eq!(value["max_tokens"], 256);
    assert_eq!(value["thinking"], json!({"budget_tokens": 128}));
    assert_eq!(value["tools"], json!([]));
}

#[test]
fn request_deserializes_round_trip() {
    let req = CompletionRequest::new("model", Vec::new())
        .with_temperature(0.5)
        .with_thinking(ThinkingConfig {
            budget_tokens: Some(128),
            effort: None,
        });

    let round_tripped: CompletionRequest =
        serde_json::from_value(serde_json::to_value(&req).expect("serialize")).expect("deserialize");
    assert_eq!(round_tripped.model, req.model);
    assert_eq!(round_tripped.temperature, req.temperature);
    assert_eq!(round_tripped.thinking, req.thinking);
}

// ---------------------------------------------------------------------------
// ToolCallDelta
// ---------------------------------------------------------------------------

#[test]
fn tool_call_delta_equality_and_inequality() {
    let a = ToolCallDelta {
        index: 0,
        id: Some("call_1".to_string()),
        name: Some("grep".to_string()),
        arguments_delta: "{\"path\": \"".to_string(),
    };
    let b = ToolCallDelta {
        index: 0,
        id: Some("call_1".to_string()),
        name: Some("grep".to_string()),
        arguments_delta: "{\"path\": \"".to_string(),
    };
    let c = ToolCallDelta {
        index: 1,
        ..a.clone()
    };
    assert_eq!(a, b);
    assert_ne!(a, c);
}

// ---------------------------------------------------------------------------
// StreamChunk variants
// ---------------------------------------------------------------------------

#[test]
fn stream_chunk_thinking_and_content() {
    let thinking = StreamChunk::Thinking("consider this".to_string());
    let content = StreamChunk::Content("hello world".to_string());

    assert!(matches!(&thinking, StreamChunk::Thinking(t) if t == "consider this"));
    assert!(matches!(&content, StreamChunk::Content(t) if t == "hello world"));
    assert_ne!(thinking, content);
}

#[test]
fn stream_chunk_tool_call() {
    let delta = ToolCallDelta {
        index: 2,
        id: Some("call_9".to_string()),
        name: Some("write".to_string()),
        arguments_delta: "{\"content\":".to_string(),
    };
    let chunk = StreamChunk::ToolCall(delta.clone());
    assert!(matches!(chunk, StreamChunk::ToolCall(d) if d == delta));
}

#[test]
fn stream_chunk_usage() {
    let usage = TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        input_tokens: 100,
        output_tokens: 50,
        reasoning_tokens: 25,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        ..Default::default()
    };
    let chunk = StreamChunk::Usage(usage);
    assert!(matches!(chunk, StreamChunk::Usage(u) if u.total() == 150));
}

#[test]
fn stream_chunk_done_and_is_done() {
    let done = StreamChunk::Done(None);
    assert!(done.is_done());

    let content = StreamChunk::Content("x".to_string());
    assert!(!content.is_done());
}

#[test]
fn stream_chunk_equality_across_variants() {
    let a = StreamChunk::Content("same".to_string());
    let b = StreamChunk::Content("same".to_string());
    let c = StreamChunk::Content("other".to_string());
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_ne!(a, StreamChunk::Done(None));
}
