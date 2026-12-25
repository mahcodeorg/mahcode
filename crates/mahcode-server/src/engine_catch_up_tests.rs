//! Tests for the pure catch-up formatter.

use chrono::Utc;
use mahcode_core::{MessageId, Role, SessionId};

use super::catch_up_block;
use crate::db::MessageRecord;

fn msg(role: Role, content: &str) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(),
        session_id: SessionId::new(),
        role,
        content: content.to_string(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
        tool_calls: Vec::new(),
    }
}

const HEAD: &str = "[mahcode: messages exchanged while another model was active in this session]\n\n";
const TAIL: &str = "[end of catch-up]\n\n";

#[test]
fn nothing_to_replay_is_none() {
    assert!(catch_up_block(&[], &Default::default(), "hi", 40_000).is_none());
    assert!(catch_up_block(&[msg(Role::User, "hi")], &Default::default(), "hi", 40_000).is_none(), "only the current prompt");
}

#[test]
fn filters_empty_tool_and_system_messages_and_keeps_order() {
    let messages = [
        msg(Role::User, "first"),
        msg(Role::System, "sys"),
        msg(Role::Assistant, "   "),
        msg(Role::Tool, "tool out"),
        msg(Role::Assistant, " second "),
    ];
    let block = catch_up_block(&messages, &Default::default(), "now", 40_000).unwrap().text;
    assert_eq!(block, format!("{HEAD}User: first\n\nAssistant: second\n\n{TAIL}"));
}

#[test]
fn excludes_exactly_one_occurrence_of_the_current_prompt() {
    let messages = [msg(Role::User, "again"), msg(Role::Assistant, "ok"), msg(Role::User, "again")];
    let block = catch_up_block(&messages, &Default::default(), "again", 40_000).unwrap().text;
    assert_eq!(block, format!("{HEAD}User: again\n\nAssistant: ok\n\n{TAIL}"));
}

#[test]
fn cap_keeps_the_newest_messages_and_notes_the_omission() {
    let messages = [msg(Role::User, "old message"), msg(Role::Assistant, "newer"), msg(Role::User, "newest")];
    // "Assistant: newer\n\n" (5 tokens) + "User: newest\n\n" (4) fit in 9.
    let block = catch_up_block(&messages, &Default::default(), "prompt", 9).unwrap();
    assert_eq!((block.included, block.omitted), (2, 1));
    assert_eq!(block.text, format!("{HEAD}[earlier messages omitted]\n\nAssistant: newer\n\nUser: newest\n\n{TAIL}"));
}
