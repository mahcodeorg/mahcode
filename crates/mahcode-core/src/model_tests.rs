//! Unit tests for the domain model module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `model.rs`.

use std::collections::HashSet;
use std::str::FromStr;

use super::*;

use serde_json::json;

// ---------------------------------------------------------------------------
// SessionId / MessageId
// ---------------------------------------------------------------------------

#[test]
fn session_id_new_generates_unique_ids() {
    let a = SessionId::new();
    let b = SessionId::new();
    assert_ne!(a, b);
}

#[test]
fn session_id_display_and_from_str() {
    let id = SessionId::new();
    let rendered = id.to_string();
    let parsed: SessionId = rendered.parse().expect("valid UUID must parse");
    assert_eq!(id, parsed);
    assert_eq!(parsed.to_string(), rendered);

    assert!(SessionId::from_str("not-a-uuid").is_err());
    assert!(SessionId::from_str("123").is_err());
}

#[test]
fn inference_session_id_has_native_prefix_and_base62_suffix() {
    let id = inference_session_id();
    assert!(id.starts_with("ses_"));
    let suffix = &id["ses_".len()..];
    assert_eq!(suffix.len(), 26);
    assert!(suffix[..12].bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(suffix[12..].bytes().all(|byte| {
        byte.is_ascii_digit() || byte.is_ascii_uppercase() || byte.is_ascii_lowercase()
    }));
}

#[test]
fn inference_session_ids_are_unique_when_minted() {
    assert_ne!(inference_session_id(), inference_session_id());
}

#[test]
fn message_id_display_and_from_str() {
    let id = MessageId::new();
    let rendered = id.to_string();
    let parsed: MessageId = rendered.parse().expect("valid UUID must parse");
    assert_eq!(id, parsed);
    assert_eq!(parsed.to_string(), rendered);

    assert!(MessageId::from_str("not-a-uuid").is_err());
}

#[test]
fn ids_are_hashable() {
    let id = SessionId::new();
    let mut set = HashSet::new();
    set.insert(id);
    assert!(set.contains(&id));
}

// ---------------------------------------------------------------------------
// Role
// ---------------------------------------------------------------------------

#[test]
fn role_serializes_to_lowercase() {
    assert_eq!(serde_json::to_string(&Role::System).unwrap(), "\"system\"");
    assert_eq!(serde_json::to_string(&Role::User).unwrap(), "\"user\"");
    assert_eq!(
        serde_json::to_string(&Role::Assistant).unwrap(),
        "\"assistant\""
    );
    assert_eq!(serde_json::to_string(&Role::Tool).unwrap(), "\"tool\"");
}

#[test]
fn role_deserializes_from_lowercase() {
    assert_eq!(
        serde_json::from_str::<Role>("\"system\"").unwrap(),
        Role::System
    );
    assert_eq!(
        serde_json::from_str::<Role>("\"user\"").unwrap(),
        Role::User
    );
    assert_eq!(
        serde_json::from_str::<Role>("\"assistant\"").unwrap(),
        Role::Assistant
    );
    assert_eq!(
        serde_json::from_str::<Role>("\"tool\"").unwrap(),
        Role::Tool
    );
    assert!(serde_json::from_str::<Role>("\"unknown\"").is_err());
}

// ---------------------------------------------------------------------------
// Message constructors
// ---------------------------------------------------------------------------

#[test]
fn message_user_constructor() {
    let session_id = SessionId::new();
    let msg = Message::user(session_id, "hello world".to_string());
    assert_eq!(msg.session_id, session_id);
    assert_eq!(msg.role, Role::User);
    assert_eq!(msg.content, "hello world");
    assert!(msg.tool_calls.is_empty());
    assert!(msg.tool_results.is_empty());
}

#[test]
fn message_assistant_constructor() {
    let session_id = SessionId::new();
    let msg = Message::assistant(session_id, "beep boop");
    assert_eq!(msg.role, Role::Assistant);
    assert_eq!(msg.content, "beep boop");
}

#[test]
fn message_system_constructor() {
    let session_id = SessionId::new();
    let msg = Message::system(session_id, "system prompt");
    assert_eq!(msg.role, Role::System);
    assert_eq!(msg.content, "system prompt");
}

#[test]
fn message_tool_constructor() {
    let session_id = SessionId::new();
    let msg = Message::tool(session_id, "call-1", "the output", false);
    assert_eq!(msg.role, Role::Tool);
    assert_eq!(msg.content, "the output");
    assert_eq!(msg.tool_results.len(), 1);
    let result = &msg.tool_results[0];
    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.output, "the output");
    assert!(!result.is_error);

    let error_msg = Message::tool(session_id, "call-2", "boom", true);
    assert!(error_msg.tool_results[0].is_error);
}

// ---------------------------------------------------------------------------
// TokenUsage
// ---------------------------------------------------------------------------

#[test]
fn token_usage_default_is_zero() {
    let usage = TokenUsage::default();
    assert_eq!(usage.input_tokens, 0);
    assert_eq!(usage.output_tokens, 0);
    assert_eq!(usage.reasoning_tokens, 0);
    assert_eq!(usage.cache_read_tokens, 0);
    assert_eq!(usage.cache_write_tokens, 0);
    assert_eq!(usage.total(), 0);
}

#[test]
fn token_usage_total_is_input_plus_output() {
    let usage = TokenUsage {
        input_tokens: 100,
        output_tokens: 250,
        reasoning_tokens: 400,
        cache_read_tokens: 50,
        cache_write_tokens: 10,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    };
    assert_eq!(usage.total(), 350);
}

#[test]
fn token_usage_serde_roundtrip() {
    let usage = TokenUsage {
        input_tokens: 123,
        output_tokens: 456,
        reasoning_tokens: 78,
        cache_read_tokens: 9,
        cache_write_tokens: 3,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    };
    let json = serde_json::to_string(&usage).unwrap();
    let back: TokenUsage = serde_json::from_str(&json).unwrap();
    assert_eq!(usage, back);
}

// ---------------------------------------------------------------------------
// Message thinking / token_usage builders
// ---------------------------------------------------------------------------

#[test]
fn message_with_thinking_chains() {
    let session_id = SessionId::new();
    let msg =
        Message::assistant(session_id, "final answer").with_thinking("step-by-step reasoning");
    assert_eq!(msg.thinking.as_deref(), Some("step-by-step reasoning"));
    assert_eq!(msg.token_usage, None);
}

#[test]
fn message_with_token_usage_chains() {
    let session_id = SessionId::new();
    let usage = TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        input_tokens: 10,
        output_tokens: 20,
        ..TokenUsage::default()
    };
    let msg = Message::user(session_id, "prompt").with_token_usage(usage);
    assert_eq!(msg.token_usage, Some(usage));
    assert_eq!(msg.thinking, None);
    assert_eq!(usage.total(), 30);
}

#[test]
fn message_serde_roundtrip_with_thinking_and_usage() {
    let session_id = SessionId::new();
    let msg = Message::assistant(session_id, "done")
        .with_thinking("hidden chain of thought")
        .with_token_usage(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 7,
            output_tokens: 11,
            ..TokenUsage::default()
        });

    let json = serde_json::to_string(&msg).unwrap();
    let back: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(msg, back);
    assert_eq!(back.thinking, Some("hidden chain of thought".to_string()));
    assert_eq!(
        back.token_usage,
        Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 7,
            output_tokens: 11,
            ..TokenUsage::default()
        })
    );
}

#[test]
fn message_serde_roundtrip_without_thinking_and_usage() {
    let session_id = SessionId::new();
    let msg = Message::user(session_id, "plain prompt");

    let json = serde_json::to_string(&msg).unwrap();
    let back: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(msg, back);
    assert_eq!(back.thinking, None);
    assert_eq!(back.token_usage, None);
}

#[test]
fn message_deserializes_legacy_json_without_new_fields() {
    let session_id = SessionId::new();
    let json = serde_json::json!({
        "id": session_id.to_string(),
        "session_id": session_id.to_string(),
        "role": "user",
        "content": "legacy message",
        "tool_calls": [],
        "tool_results": [],
        "created_at": "2024-01-01T00:00:00Z",
    });
    let msg: Message = serde_json::from_str(&json.to_string()).unwrap();
    assert_eq!(msg.thinking, None);
    assert_eq!(msg.token_usage, None);
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

#[test]
fn session_new_defaults() {
    let parent = SessionId::new();
    let session = Session::new("coding-agent", "my-project".to_string(), Some(parent));
    assert_eq!(session.agent, "coding-agent");
    assert_eq!(session.project_id, "my-project");
    assert_eq!(session.parent_session_id, Some(parent));
    assert_eq!(session.status, SessionStatus::Running);
    assert!(session.title.is_none());
    assert!(session.created_at <= session.updated_at);
    assert!(Utc::now() >= session.created_at);
}

#[test]
fn session_new_no_parent() {
    let session = Session::new("coding-agent", "my-project", None);
    assert_eq!(session.parent_session_id, None);
}

// ---------------------------------------------------------------------------
// Serde roundtrips
// ---------------------------------------------------------------------------

#[test]
fn tool_call_serde_roundtrip() {
    let call = ToolCall {
        id: "call-1".to_string(),
        name: "read".to_string(),
        arguments: json!({ "path": "src/lib.rs" }),
    };
    let json = serde_json::to_string(&call).unwrap();
    let back: ToolCall = serde_json::from_str(&json).unwrap();
    assert_eq!(call, back);
}

#[test]
fn tool_result_serde_roundtrip() {
    let result = ToolResult {
        call_id: "call-1".to_string(),
        output: "file contents".to_string(),
        is_error: false,
        images: Vec::new(),
    };
    let json = serde_json::to_string(&result).unwrap();
    let back: ToolResult = serde_json::from_str(&json).unwrap();
    assert_eq!(result, back);
}

#[test]
fn message_serde_roundtrip() {
    let session_id = SessionId::new();
    let mut msg = Message::user(session_id, "hello");
    msg.id = MessageId::new();
    msg.tool_calls.push(ToolCall {
        id: "c1".to_string(),
        name: "grep".to_string(),
        arguments: json!({ "pattern": "TODO" }),
    });

    let json = serde_json::to_string(&msg).unwrap();
    let back: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(msg, back);
    assert_eq!(back.session_id, session_id);
    assert_eq!(back.role, Role::User);
}

#[test]
fn session_serde_roundtrip() {
    let parent = SessionId::new();
    let mut session = Session::new("coding-agent", "my-project", Some(parent));
    session.title = Some("my session".to_string());
    session.status = SessionStatus::Idle;

    let json = serde_json::to_string(&session).unwrap();
    let back: Session = serde_json::from_str(&json).unwrap();
    assert_eq!(session, back);
    assert_eq!(back.status, SessionStatus::Idle);
    assert_eq!(back.parent_session_id, Some(parent));
}

#[test]
fn accumulate_sums_counters_but_later_context_wins() {
    let mut total = TokenUsage { input_tokens: 10, context_tokens: Some(100), ..Default::default() };
    total.accumulate(&TokenUsage { input_tokens: 5, context_tokens: Some(60), ..Default::default() });
    assert_eq!(total.input_tokens, 15);
    assert_eq!(total.context_tokens, Some(60));
    total.accumulate(&TokenUsage { input_tokens: 1, context_tokens: None, ..Default::default() });
    assert_eq!(total.context_tokens, Some(60));
}

#[test]
fn context_tokens_is_optional_in_json() {
    let old: TokenUsage = serde_json::from_str(r#"{"input_tokens":8,"output_tokens":2,"reasoning_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0}"#).unwrap();
    assert_eq!(old.context_tokens, None);
    assert!(!serde_json::to_string(&old).unwrap().contains("context_tokens"));
    let call = TokenUsage { input_tokens: 8, cache_read_tokens: 700, cache_write_tokens: 4, ..Default::default() };
    assert_eq!(call.prompt_tokens(), 712);
    assert_eq!(call.with_single_call_context().context_tokens, Some(712));
}

#[test]
fn context_window_is_optional_and_later_value_wins() {
    let old: TokenUsage = serde_json::from_str(r#"{"input_tokens":8,"output_tokens":2,"reasoning_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0}"#).unwrap();
    assert_eq!(old.context_window, None);
    assert!(!serde_json::to_string(&old).unwrap().contains("context_window"));
    let mut total = TokenUsage { context_window: Some(200_000), ..Default::default() };
    total.accumulate(&TokenUsage { context_window: Some(1_000_000), ..Default::default() });
    total.accumulate(&TokenUsage::default());
    assert_eq!(total.context_window, Some(1_000_000));
}
