//! A reply that arrives only in the engine's final `result` must reach open
//! chats as live text, once.

use mahcode_core::SystemEvent;

use super::*;
use crate::external_stream::parse_engine_line;

/// Feed engine stdout lines through one turn; returns the live and the stored text.
fn replies(engine: ExternalEngineKind, lines: &[&str]) -> (String, String) {
    let (state, _dir, session) = setup();
    let mut events = state.event_bus.subscribe();
    let mut turn = TurnState::new(engine, session, None);
    turn.prompts_sent = 1;
    for line in lines {
        let parsed = parse_engine_line(engine, line);
        assert!(!parsed.is_empty(), "unparsed line: {line}");
        for event in parsed {
            turn.apply(&state, event);
        }
    }
    let mut live = String::new();
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::TokenDelta { delta, .. } => live.push_str(&delta),
            SystemEvent::TurnCompleted { .. } => break,
            _ => {}
        }
    }
    let stored = state.db.list_messages(&session).unwrap().iter().map(|m| m.content.as_str()).collect();
    (live, stored)
}

fn both(text: &str) -> (String, String) {
    (text.to_string(), text.to_string())
}

const AGY_THOUGHT: &str = r#"{"event":"step_update","step_update":{"step_index":1,"state":"ACTIVE","step_type":"agent_response","thought":"hm"}}"#;
const AGY_TEXT: &str = r#"{"event":"step_update","step_update":{"step_index":2,"state":"ACTIVE","step_type":"agent_response","text_delta":"All done."}}"#;
const AGY_PREFIX: &str = r#"{"event":"step_update","step_update":{"step_index":2,"state":"ACTIVE","step_type":"agent_response","text_delta":"All "}}"#;
const AGY_TOOL: &str = r#"{"event":"step_update","step_update":{"step_index":3,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"parameters":{},"output":"ok"}}}"#;
const AGY_RESULT: &str = r#"{"event":"result","result":{"status":"SUCCESS","response":"All done."}}"#;

#[test]
fn antigravity_reply_only_in_the_result_is_sent_live() {
    assert_eq!(replies(ExternalEngineKind::Antigravity, &[AGY_THOUGHT, AGY_RESULT]), both("All done."));
}

#[test]
fn a_streamed_reply_is_not_sent_again() {
    let agy = ExternalEngineKind::Antigravity;
    assert_eq!(replies(agy, &[AGY_TEXT, AGY_RESULT]), both("All done."));
    assert_eq!(replies(agy, &[AGY_PREFIX, AGY_RESULT]), both("All "));
    assert_eq!(replies(agy, &[AGY_TEXT, AGY_TOOL, AGY_RESULT]), both("All done."));
    // Thinking after a tool opens a new step message with no text yet.
    assert_eq!(replies(agy, &[AGY_TEXT, AGY_TOOL, AGY_THOUGHT, AGY_RESULT]), both("All done."));
}

#[test]
fn a_later_turn_may_repeat_an_earlier_reply() {
    let sent = replies(ExternalEngineKind::Antigravity, &[AGY_TEXT, AGY_RESULT, AGY_RESULT]);
    assert_eq!(sent.1, "All done.All done.");
}

#[test]
fn claude_reply_only_in_the_result_is_sent_live() {
    let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"All done."}"#;
    assert_eq!(replies(ExternalEngineKind::ClaudeCode, &[line]), both("All done."));
}

#[test]
fn codex_failure_text_only_in_the_result_is_sent_live() {
    let line = r#"{"type":"turn.failed","error":{"message":"boom"}}"#;
    assert_eq!(replies(ExternalEngineKind::Codex, &[line]), both("Codex turn failed: boom"));
}
