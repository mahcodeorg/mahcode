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
