use mahcode_core::{SessionId, SystemEvent};
use mahcode_tui::WsServerMessage;
use tokio::sync::mpsc;

use super::{completed_active_session, newest_queued_session};

#[test]
fn only_active_session_turn_completion_triggers_a_refresh() {
    let active = SessionId::new();
    let other = SessionId::new();
    let completed = WsServerMessage::Event(SystemEvent::TurnCompleted {
        session_id: active,
        duration_ms: 100,
    });

    assert_eq!(
        completed_active_session(&completed, Some(active)),
        Some(active)
    );
    assert_eq!(completed_active_session(&completed, Some(other)), None);
    assert_eq!(completed_active_session(&completed, None), None);
    assert_eq!(
        completed_active_session(&WsServerMessage::Pong, Some(active)),
        None
    );
}

#[tokio::test]
async fn queued_refreshes_coalesce_to_the_newest_session() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let first = SessionId::new();
    let newest = SessionId::new();
    tx.send(first).expect("queue first request");
    tx.send(newest).expect("queue newest request");

    assert_eq!(newest_queued_session(&mut rx), Some(newest));
    assert_eq!(newest_queued_session(&mut rx), None);
}
