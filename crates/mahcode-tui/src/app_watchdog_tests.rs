use super::*;

#[test]
fn watchdog_messages_are_attributed_in_transcript() {
    let mut app = App::new();
    let session = SessionId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(session) },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogMessage {
            session_id: session,
            message_id: mahcode_core::MessageId::new(),
            kind: "follow-up".to_string(),
            content: "Continue the latest work.".to_string(),
        }),
        &ws_sender(),
    );
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::System(message)) if message == "[Watchdog follow-up] Continue the latest work."
    ));
}

#[test]
fn watchdog_status_hydrates_enabled_frequency_and_running_state() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(session) },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            enabled: true,
            frequency_seconds: Some(600),
            running: true,
        }),
        &ws_sender(),
    );
    assert!(app.watchdog_enabled);
    assert_eq!(app.watchdog_frequency_seconds, Some(600));
    assert!(app.watchdog_running);
}
