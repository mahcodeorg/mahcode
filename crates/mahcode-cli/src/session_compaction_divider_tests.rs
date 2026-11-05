use super::*;

use mahcode_core::{SessionId, SessionStatus};
use mahcode_server::{MessageRecord, SessionRecord};
use mahcode_tui::{TranscriptItem, WsServerMessage};

#[test]
fn idle_post_subscribe_reconciliation_preserves_manual_compaction_dividers() {
    let session_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.transcript
        .push(TranscriptItem::User("question".to_string()));
    app.append_compaction_divider(session_id, "--- Compaction Started ---");
    app.transcript.push(TranscriptItem::Assistant {
        content: "condensed summary".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    app.append_compaction_divider(session_id, "--- Compaction Completed ---");

    let messages = [("user", "question"), ("assistant", "condensed summary")]
        .into_iter()
        .map(|(role, content)| {
            serde_json::from_value::<MessageRecord>(serde_json::json!({
                "id": mahcode_core::MessageId::new(),
                "session_id": session_id,
                "role": role,
                "content": content,
                "thinking": null,
                "token_usage": null,
                "created_at": "2025-01-01T00:00:00Z",
                "tool_calls": []
            }))
            .expect("history message deserializes")
        })
        .collect();
    let revision = app.session_view_revision();
    let idle_event = WsServerMessage::Event(mahcode_core::SystemEvent::SessionStatusChanged {
        session_id,
        status: SessionStatus::Idle,
    });
    assert_eq!(
        super::super::session_switch::history_refresh_after_subscribe(
            &idle_event,
            Some(session_id)
        ),
        Some(session_id)
    );
    apply_history_snapshot(
        &mut app,
        session_id,
        revision,
        HistoryLoadKind::PostSubscribeReconciliation,
        SessionHistorySnapshot {
            messages,
            children: Vec::<SessionRecord>::new(),
            parent_status: Some(SessionStatus::Idle),
            parent_status_changed_at: None,
        },
    );

    let rows = app
        .transcript
        .items()
        .iter()
        .map(|item| match item {
            TranscriptItem::User(text) => text.as_str(),
            TranscriptItem::Assistant { content, .. } => content.as_str(),
            TranscriptItem::System(text) => text.as_str(),
            _ => "other",
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            "question",
            "--- Compaction Started ---",
            "condensed summary",
            "--- Compaction Completed ---"
        ]
    );
}
