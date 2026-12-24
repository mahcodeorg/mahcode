//! Where a personal bot's turn ends.

use chrono::Utc;
use mahcode_core::{MessageId, Role, SessionId};

use super::turn_end;
use crate::db::{MessageRecord, ToolCallRecord};

fn message(role: Role) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(),
        session_id: SessionId::new(),
        role,
        content: "text".into(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
        tool_calls: Vec::new(),
    }
}

#[test]
fn a_later_turn_of_the_owner_is_left_out() {
    let history = [
        message(Role::User),
        message(Role::Assistant),
        message(Role::User),
        message(Role::Assistant),
    ];
    assert_eq!(turn_end(&history, 0, &[history[0].id]), 2);
    // Unless that later message is itself waiting for an answer.
    let both = [history[0].id, history[2].id];
    assert_eq!(turn_end(&history, 0, &both), 4);
}

#[test]
fn a_steer_between_tool_steps_stays_in_the_turn() {
    let mut calling = message(Role::Assistant);
    calling.tool_calls = vec![ToolCallRecord {
        id: "c".into(),
        session_id: calling.session_id,
        message_id: Some(calling.id),
        tool_name: "read".into(),
        arguments: serde_json::json!({}),
        result: None,
        is_error: false,
        duration_ms: None,
        created_at: Utc::now(),
    }];
    let history = [
        message(Role::User),
        calling,
        message(Role::User),
        message(Role::Assistant),
    ];
    assert_eq!(turn_end(&history, 0, &[history[0].id]), 4);
}
