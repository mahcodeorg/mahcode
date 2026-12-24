//! Retry idempotency tests for WebSocket message dispatch.

use mahcode_core::{MessageId, SessionId};

use super::dispatch_tests::test_state;
use super::dispatch_turn_with_message_id;

#[tokio::test]
async fn repeated_stable_message_id_is_acknowledged_without_duplicate_dispatch() {
    let (mut state, _) = test_state();
    state.models.clear();
    state.default_model = None;
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let (ack_tx, mut ack_rx) = crate::ws_outbox::channel(crate::ws_outbox::MAX_QUEUED_BYTES);

    for _ in 0..2 {
        dispatch_turn_with_message_id(
            state.clone(),
            session_id,
            "durable retry".into(),
            None,
            Some(message_id),
            Some(ack_tx.clone()),
        )
        .await;
    }

    assert_eq!(state.db.list_messages(&session_id).unwrap().len(), 1);
    let expected =
        serde_json::to_string(&crate::ws::ServerMessage::MessageAccepted { message_id }).unwrap();
    assert_eq!(ack_rx.try_recv().unwrap(), expected);
    assert_eq!(ack_rx.try_recv().unwrap(), expected);
    assert!(ack_rx.try_recv().is_err());
}
