//! Sizes of compacted sessions: what is counted, kept and shown.

use chrono::Utc;
use mahcode_core::stored_output::REMOVED_IMAGE_DATA_NOTE;
use mahcode_core::{Message, Role, Session, SessionId, SessionStatus, TokenUsage, ToolCall};
use serde_json::json;

use super::*;
use crate::automation_test_support::{PROJECT, harness};
use crate::bot_compactor::BOT_CHECKPOINT_DIVIDER_PREFIX;
use crate::bot_compactor_split::{format_external_seed_block, split_messages_preserving_tail};
use crate::db::ToolCallRecord;

fn session(state: &AppState) -> SessionId {
    let id = SessionId::new();
    let now = Utc::now();
    state
        .db
        .insert_session(&Session {
            id,
            project_id: PROJECT.into(),
            parent_session_id: None,
            agent: "Code".into(),
            title: Some("Compacted".into()),
            status: SessionStatus::Idle,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        })
        .expect("insert session");
    id
}

/// What `read` used to store for a screenshot of roughly 500 KB.
fn old_image_output() -> String {
    format!(
        "[Image: /w/shot.png (image/png, 500000 bytes)]\n\n[Data URL: data:image/png;base64,{}]\n",
        "A".repeat(670_000)
    )
}

/// Persist one turn whose tool call returned `output`, as a turn does.
fn stored_turn(state: &AppState, sid: SessionId, label: &str, output: &str) {
    let user = Message::user(sid, format!("user {label}"));
    let assistant = Message::assistant(sid, format!("reply {label}"));
    state.db.insert_message(&user).expect("user");
    state.db.insert_message(&assistant).expect("assistant");
    state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: format!("{}:call-{label}", assistant.id),
            session_id: sid,
            message_id: Some(assistant.id),
            tool_name: "read".into(),
            arguments: json!({ "path": "/w/shot.png" }),
            result: Some(output.to_string()),
            is_error: false,
            duration_ms: None,
            created_at: Utc::now(),
        })
        .expect("tool call");
}

fn image_turns(state: &AppState, sid: SessionId) {
    stored_turn(state, sid, "one", "plain result");
    stored_turn(state, sid, "two", &old_image_output());
    stored_turn(state, sid, "three", &old_image_output());
    stored_turn(state, sid, "four", "plain result");
}

#[test]
fn stored_image_data_is_stripped_on_load_and_kept_in_the_database() {
    let h = harness();
    let sid = session(&h.state);
    image_turns(&h.state, sid);

    let history = load_session_history(&h.state.db, &sid).expect("history");

    let outputs: Vec<&str> = history
        .iter()
        .filter(|m| m.role == Role::Tool)
        .map(|m| m.content.as_str())
        .collect();
    assert_eq!(outputs.len(), 4);
    assert!(outputs.iter().all(|o| !o.contains("base64")));
    assert!(outputs[1].contains("/w/shot.png") && outputs[1].contains(REMOVED_IMAGE_DATA_NOTE));
    let stored = h.state.db.list_tool_calls(&sid).expect("calls");
    assert!(stored.iter().any(|c| c.result.as_deref() == Some(old_image_output().as_str())));
}

#[test]
fn a_tail_with_old_screenshots_keeps_the_configured_turns() {
    let h = harness();
    let sid = session(&h.state);
    image_turns(&h.state, sid);
    let history = load_session_history(&h.state.db, &sid).expect("history");

    let split = split_messages_preserving_tail(&history, None, 3);

    assert_eq!(split.kept_turns, 3);
    assert!(sent_tokens(&split.tail) < 500, "{}", sent_tokens(&split.tail));
}

fn checkpoint(state: &AppState, sid: SessionId, tail_start: &Message, stamp: u64) -> BotCheckpointRecord {
    let mut divider = Message::system(sid, format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} compacted\n\nSummary"));
    divider.token_usage = Some(TokenUsage {
        input_tokens: stamp,
        context_tokens: Some(stamp),
        ..Default::default()
    });
    state.db.insert_message(&divider).expect("divider");
    let cp = BotCheckpointRecord {
        id: uuid::Uuid::new_v4().to_string(),
        bot_id: None,
        session_id: sid,
        summary: "Summary".into(),
        tail_start_message_id: Some(tail_start.id.to_string()),
        divider_message_id: Some(divider.id.to_string()),
        compactor_model: "openai/test".into(),
        context_tokens_before: Some(140_000),
        pending_external_seed: true,
        created_at: Utc::now().timestamp_millis(),
    };
    state.db.insert_bot_checkpoint(&cp).expect("checkpoint");
    cp
}

#[test]
fn an_inflated_stamp_is_corrected_until_a_reply_reports_usage() {
    let h = harness();
    let sid = session(&h.state);
    image_turns(&h.state, sid);
    let history = load_session_history(&h.state.db, &sid).expect("history");
    let cp = checkpoint(&h.state, sid, &history[0], 691_523);

    let size = effective_context_tokens_for_checkpoint(&h.state, &cp, Some(140_000)).expect("size");
    assert!(size < 1_000, "{size}");

    let mut page = h.state.db.list_messages(&sid).expect("messages");
    correct_divider_usage(&h.state, sid, &mut page);
    let shown = page.last().and_then(|m| m.token_usage.as_ref()).expect("usage");
    assert_eq!(shown.context_tokens, Some(size));
    let stored = h.state.db.list_messages(&sid).expect("messages");
    assert_eq!(
        stored.last().and_then(|m| m.token_usage.as_ref()?.context_tokens),
        Some(691_523)
    );

    let mut reply = Message::assistant(sid, "after");
    reply.token_usage = Some(TokenUsage { context_tokens: Some(9_000), input_tokens: 9_000, ..Default::default() });
    h.state.db.insert_message(&reply).expect("reply");
    assert_eq!(
        effective_context_tokens_for_checkpoint(&h.state, &cp, Some(9_000)),
        Some(9_000)
    );
    let mut page = h.state.db.list_messages(&sid).expect("messages");
    correct_divider_usage(&h.state, sid, &mut page);
    assert_eq!(
        page[page.len() - 2].token_usage.as_ref().and_then(|u| u.context_tokens),
        Some(691_523),
        "a superseded stamp is not shown, so it is left as it is"
    );
}

#[test]
fn the_external_seed_bounds_tool_output() {
    let sid = SessionId::new();
    let mut call = Message::assistant(sid, "running");
    call.tool_calls.push(ToolCall { id: "c".into(), name: "shell".into(), arguments: json!({}) });
    let tail = vec![
        Message::user(sid, "go"),
        call,
        Message::tool(sid, "c", "x".repeat(500_000), false),
    ];

    let seed = format_external_seed_block("Summary", &tail);

    assert!(seed.len() < 40_000, "{}", seed.len());
    assert!(seed.contains("[Tool output truncated"));
}

#[test]
fn the_system_prompt_and_tools_are_read_off_the_first_reply() {
    let h = harness();
    let sid = session(&h.state);
    let question = Message::user(sid, "q".repeat(400));
    let mut reply = Message::assistant(sid, "a");
    reply.token_usage = Some(TokenUsage { context_tokens: Some(27_100), input_tokens: 27_100, ..Default::default() });
    let mut history = vec![question, reply];

    assert_eq!(prompt_overhead(&h.state, sid, &history), 27_000);

    // A large history before the first measurement leaves nothing to tell.
    history[0].content = "q".repeat(100_000);
    assert_eq!(prompt_overhead(&h.state, sid, &history), 0);
}
