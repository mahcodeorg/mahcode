use super::*;
use crate::TranscriptItem;

#[test]
fn pending_stream_keeps_updating_after_history_rebuild() {
    let mut app = App::new();
    let message = MessageId::new();
    app.ensure_pending(message).content = "first".into();
    app.refresh_pending();
    app.transcript.clear();
    app.transcript
        .push(TranscriptItem::User("older prompt".into()));
    app.rebase_pending_after_history();
    let child = mahcode_core::SessionId::new();
    let inserted = app.restore_child_summary_at_transcript_index(
        child,
        "coder".into(),
        "running".into(),
        Some("task".into()),
        crate::ChildSummaryMetadata::default(),
        Some(1),
    );
    assert!(inserted);
    app.ensure_pending(message).content.push_str(" second");
    app.refresh_pending();

    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::User(text) if text == "older prompt")
    );
    assert!(
        matches!(&app.transcript.items()[1], TranscriptItem::Assistant { tools, .. } if tools.iter().any(|tool| tool.subagent_session_id == Some(child)))
    );
    assert!(
        matches!(&app.transcript.items()[2], TranscriptItem::Assistant { content, .. } if content == "first second")
    );
}

#[test]
fn live_stream_with_no_history_survives_synthetic_child_insertion() {
    let mut app = App::new();
    let message = MessageId::new();
    app.ensure_pending(message).content = "working".into();
    app.refresh_pending();
    app.transcript.clear();
    app.rebase_pending_after_history();
    let child = mahcode_core::SessionId::new();
    assert!(app.restore_child_summary_at_transcript_index(
        child,
        "coder".into(),
        "running".into(),
        Some("task".into()),
        crate::ChildSummaryMetadata::default(),
        Some(0),
    ));
    app.ensure_pending(message).content.push_str(" now");
    app.refresh_pending();

    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::Assistant { tools, .. } if tools.iter().any(|tool| tool.subagent_session_id == Some(child)))
    );
    assert!(
        matches!(&app.transcript.items()[1], TranscriptItem::Assistant { content, .. } if content == "working now")
    );
}

#[test]
fn catalog_refresh_keeps_unmatched_and_live_linked_children_during_insertions() {
    use crate::app::{PendingAssistant, PendingTool};
    use crate::widgets::tool_card::ToolCardState;
    use std::time::Instant;

    let mut app = App::new();
    let message = MessageId::new();
    let linked = mahcode_core::SessionId::new();
    let unmatched = mahcode_core::SessionId::new();
    let mut card = ToolCardState::subagent("reviewer", "review");
    card.subagent_session_id = Some(linked);
    let row = app.transcript.push(TranscriptItem::Assistant {
        content: "working".into(),
        thinking: None,
        tools: vec![card.clone()],
        duration: None,
    });
    app.pending_assistant = Some(PendingAssistant {
        message_id: message,
        content: "working".into(),
        thinking: None,
        tools: vec![PendingTool {
            call_id: "linked".into(),
            card,
        }],
        transcript_index: row,
        started_at: Instant::now(),
    });
    assert!(app.restore_child_summary_at_transcript_index(
        unmatched,
        "coder".into(),
        "running".into(),
        Some("different task".into()),
        crate::ChildSummaryMetadata::default(),
        Some(0),
    ));
    app.restore_child_summary_at_transcript_index(
        linked,
        "reviewer".into(),
        "completed".into(),
        Some("review".into()),
        crate::ChildSummaryMetadata::default(),
        Some(1),
    );
    app.ensure_pending(message).content.push_str(" now");
    app.refresh_pending();
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::Assistant { tools, .. }
        if tools.iter().any(|tool| tool.subagent_session_id == Some(unmatched)))
    );
    assert!(
        matches!(&app.transcript.items()[1], TranscriptItem::Assistant { content, tools, .. }
        if content == "working now" && tools.iter().any(|tool| tool.subagent_session_id == Some(linked)))
    );
}

#[test]
fn new_turn_and_steer_ack_each_invalidate_prior_history_generation() {
    let mut app = App::new();
    let idle_snapshot = app.history_input_generation();
    app.mark_local_parent_turn();
    assert_ne!(app.history_input_generation(), idle_snapshot);
    let in_flight = app.history_input_generation();
    app.handle_steer_accepted(MessageId::new());
    assert_ne!(app.history_input_generation(), in_flight);
}

#[test]
fn appended_child_report_does_not_move_live_pending_index() {
    let mut app = App::new();
    let message = MessageId::new();
    app.ensure_pending(message).content = "stream".into();
    app.refresh_pending();
    let child = mahcode_core::SessionId::new();
    app.reconcile_subagent_report(child, "coder".into(), "done".into(), true);
    app.ensure_pending(message).content.push_str(" continues");
    app.refresh_pending();
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::Assistant { content, .. } if content == "stream continues")
    );
    assert!(app.transcript.items().iter().skip(1).any(|item| matches!(item, TranscriptItem::Assistant { tools, .. } if tools.iter().any(|tool| tool.subagent_session_id == Some(child)))));
}

#[test]
fn later_history_request_supersedes_earlier_result() {
    let mut app = App::new();
    let earlier = app.next_history_request();
    let later = app.next_history_request();
    assert!(!app.is_latest_history_request(earlier));
    assert!(app.is_latest_history_request(later));
}
