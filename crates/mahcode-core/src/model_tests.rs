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
