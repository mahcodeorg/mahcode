//! Serialization roundtrip tests for the hook module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule
//! and per-file line budget.

use super::*;

use serde_json::json;

fn session_id() -> SessionId {
    SessionId::new()
}
fn message_id() -> MessageId {
    MessageId::new()
}

fn roundtrip<T>(value: T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(&value).expect("value serializes");
    let parsed: T = serde_json::from_str(&json).expect("value deserializes");
    assert_eq!(parsed, value);
    parsed
}

#[test]
fn hook_event_roundtrips_through_json() {
    let sid = session_id();
    let mid = message_id();

    for event in [
        HookEvent::SessionStart { session_id: sid },
        HookEvent::SessionEnd { session_id: sid },
        HookEvent::TurnStart {
            session_id: sid,
            message_id: mid,
        },
        HookEvent::TurnEnd {
            session_id: sid,
            message_id: mid,
        },
        HookEvent::AgentInterrupted { session_id: sid },
        HookEvent::AgentTimedOut { session_id: sid },
        HookEvent::AgentError {
            session_id: sid,
            error: "provider unavailable".to_string(),
        },
        HookEvent::PreTool {
            session_id: sid,
            message_id: mid,
            call_id: "call_1".to_string(),
            tool_name: "shell".to_string(),
            arguments: json!({"command": "echo hi"}),
        },
        HookEvent::PostTool {
            session_id: sid,
            message_id: mid,
            call_id: "call_1".to_string(),
            tool_name: "shell".to_string(),
            result: ToolResult {
                call_id: "call_1".to_string(),
                output: "hi\n".to_string(),
                is_error: false,
                images: Vec::new(),
            },
        },
        HookEvent::WatchdogTick {
            session_id: sid,
            consecutive_steps: 7,
        },
    ] {
        roundtrip(event);
    }
}

#[test]
fn hook_decision_roundtrips_through_json() {
    for decision in [
        HookDecision::Pass,
        HookDecision::BlockTool {
            reason: "too dangerous".to_string(),
        },
        HookDecision::ToolFeedback {
            output: "try again".to_string(),
        },
        HookDecision::InjectMessage {
            role: Role::System,
            content: "system reminder".to_string(),
        },
        HookDecision::Slap {
            corrective_prompt: "focus on the task".to_string(),
            restart_turn: true,
        },
    ] {
        roundtrip(decision);
    }
}

#[test]
fn hook_error_roundtrips_through_json() {
    for error in [
        HookError::ExecutionFailed("handler blew up".to_string()),
        HookError::Internal("registry invariant violated".to_string()),
    ] {
        roundtrip(error);
    }
}
