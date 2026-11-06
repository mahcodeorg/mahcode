use super::super::app_tests::ws_sender;
use super::App;
use crate::{TranscriptItem, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SystemEvent};

#[test]
fn restoring_earlier_compaction_markers_rebases_live_pending_row() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.transcript
        .push(TranscriptItem::User("request".to_string()));
    app.append_compaction_divider(session_id, "--- Compaction Started ---");
    let sender = ws_sender();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: "streamed".to_string(),
        }),
        &sender,
    );

    app.transcript.clear();
    app.transcript
        .push(TranscriptItem::User("request".to_string()));
    app.rebase_pending_after_history();
    app.restore_compaction_dividers(session_id);
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: " delta".to_string(),
        }),
        &sender,
    );

    let transcript = app.transcript.items();
    assert!(
        matches!(&transcript[1], TranscriptItem::System(text) if text == "--- Compaction Started ---")
    );
    assert!(
        matches!(&transcript[2], TranscriptItem::Assistant { content, .. } if content == "streamed delta")
    );
}

#[test]
fn automatic_compaction_appends_lifecycle_markers_without_duplication() {
    let session_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.transcript
        .push(TranscriptItem::User("request".to_string()));
    app.append_compaction_divider(session_id, "--- Compaction Started ---");
    app.append_compaction_divider(session_id, "--- Compaction Completed ---");

    let transcript = app.transcript.items();
    assert_eq!(transcript.len(), 3);
    assert!(matches!(&transcript[0], TranscriptItem::User(text) if text == "request"));
    assert!(
        matches!(&transcript[1], TranscriptItem::System(text) if text == "--- Compaction Started ---")
    );
    assert!(
        matches!(&transcript[2], TranscriptItem::System(text) if text == "--- Compaction Completed ---")
    );

    // Re-running restore (as happens during background reconciliation) must not duplicate
    app.restore_compaction_dividers(session_id);
    let transcript = app.transcript.items();
    assert_eq!(transcript.len(), 3);
}

#[test]
fn restore_compaction_dividers_does_not_duplicate_adjacent_completed_markers() {
    let session_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.transcript
        .push(TranscriptItem::User("request".to_string()));
    app.append_compaction_divider(session_id, "--- Compaction Completed ---");

    // Call restore again (e.g. during reconciliation); it must not add a second Completed divider
    app.restore_compaction_dividers(session_id);

    let transcript = app.transcript.items();
    assert_eq!(transcript.len(), 2);
    assert!(matches!(&transcript[0], TranscriptItem::User(text) if text == "request"));
    assert!(
        matches!(&transcript[1], TranscriptItem::System(text) if text == "--- Compaction Completed ---")
    );
}

#[test]
fn reconciliation_merging_shifted_durable_dividers_does_not_duplicate_completed_marker() {
    let session_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);

    // Live session had a user message, an ephemeral status card, then compaction happened
    app.transcript
        .push(TranscriptItem::User("request".to_string()));
    app.transcript
        .push(TranscriptItem::System("ephemeral note".to_string()));
    app.append_compaction_divider(session_id, "--- Compaction Started ---");
    app.append_compaction_divider(session_id, "--- Compaction Completed ---");

    // In SQLite, the ephemeral note was not persisted, so durable indices are 1, not 2
    let durable = vec![
        (1, "--- Compaction Started ---"),
        (1, "--- Compaction Completed ---"),
    ];
    app.merge_compaction_dividers(session_id, durable);
    app.restore_compaction_dividers(session_id);

    let rows = app
        .transcript
        .items()
        .iter()
        .map(|item| match item {
            TranscriptItem::System(text) => text.as_str(),
            _ => "other",
        })
        .collect::<Vec<_>>();

    let completed_count = rows
        .iter()
        .filter(|row| **row == "--- Compaction Completed ---")
        .count();
    assert_eq!(completed_count, 1, "Compaction Completed must never be duplicated: {:?}", rows);
}
