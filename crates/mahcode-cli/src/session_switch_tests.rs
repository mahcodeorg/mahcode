use mahcode_core::SessionId;
use mahcode_tui::WsServerMessage;

use super::{HistoryLoadKind, history_refresh_after_subscribe};

#[test]
fn history_refresh_waits_for_ack_of_the_active_session() {
    let active = SessionId::new();
    let other = SessionId::new();
    let matching_ack = WsServerMessage::Subscribed {
        session_id: Some(active),
    };
    let stale_ack = WsServerMessage::Subscribed {
        session_id: Some(other),
    };

    assert_eq!(
        history_refresh_after_subscribe(&matching_ack, Some(active)),
        Some(active)
    );
    assert_eq!(
        history_refresh_after_subscribe(&stale_ack, Some(active)),
        None
    );
    assert_eq!(history_refresh_after_subscribe(&matching_ack, None), None);
}

#[test]
fn post_subscribe_reconciliation_does_not_subscribe_again() {
    assert!(HistoryLoadKind::SessionSwitch.sends_subscribe_after_load());
    assert!(!HistoryLoadKind::PostSubscribeReconciliation.sends_subscribe_after_load());
}
