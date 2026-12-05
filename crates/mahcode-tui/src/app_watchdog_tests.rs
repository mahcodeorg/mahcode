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
        Some(TranscriptItem::Watchdog {
            message: Some(message),
            kind: Some(kind),
            ..
        }) if message == "Continue the latest work." && kind == "follow-up"
    ));
}

#[test]
fn watchdog_running_status_displays_active_thinking_block_and_finalizes_on_idle() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(session) },
        &ws_sender(),
    );

    // Watchdog starts evaluating
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            available: true,
            enabled: true,
            frequency_seconds: None,
            running: true,
        }),
        &ws_sender(),
    );
    assert!(app.watchdog_running);
    assert!(app.pending_watchdog.is_some());
    match app.transcript.items().last() {
        Some(TranscriptItem::Watchdog { thinking: Some(t), message, .. }) => {
            assert!(t.is_active);
            assert_eq!(message, &None);
        }
        other => panic!("expected active Watchdog item, got {other:?}"),
    }

    // Stream reasoning delta
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogThinkingDelta {
            session_id: session,
            delta: "checking git status and roadmap".to_string(),
        }),
        &ws_sender(),
    );
    match app.transcript.items().last() {
        Some(TranscriptItem::Watchdog { thinking: Some(t), .. }) => {
            assert_eq!(t.thinking, "checking git status and roadmap");
        }
        other => panic!("expected updated thinking delta, got {other:?}"),
    }

    // Watchdog finishes with no action needed
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            available: true,
            enabled: true,
            frequency_seconds: None,
            running: false,
        }),
        &ws_sender(),
    );
    assert!(!app.watchdog_running);
    assert!(app.pending_watchdog.is_none());
    match app.transcript.items().last() {
        Some(TranscriptItem::Watchdog { thinking: Some(t), message, duration, .. }) => {
            assert!(!t.is_active);
            assert_eq!(message, &None);
            assert!(duration.is_some());
        }
        other => panic!("expected finalized Watchdog item, got {other:?}"),
    }
}

#[test]
fn watchdog_running_status_finalizes_with_message_on_watchdog_message() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(session) },
        &ws_sender(),
    );

    // Watchdog starts evaluating
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            available: true,
            enabled: true,
            frequency_seconds: None,
            running: true,
        }),
        &ws_sender(),
    );

    // Watchdog produces a follow-up note
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogMessage {
            session_id: session,
            message_id: mahcode_core::MessageId::new(),
            kind: "follow-up".to_string(),
            content: "T06 is complete; record state before next dispatch.".to_string(),
        }),
        &ws_sender(),
    );

    assert!(app.pending_watchdog.is_none());
    match app.transcript.items().last() {
        Some(TranscriptItem::Watchdog { thinking: Some(t), message: Some(msg), kind: Some(k), duration }) => {
            assert!(!t.is_active);
            assert_eq!(msg, "T06 is complete; record state before next dispatch.");
            assert_eq!(k, "follow-up");
            assert!(duration.is_some());
        }
        other => panic!("expected Watchdog item with message and thinking, got {other:?}"),
    }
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
            available: true,
            frequency_seconds: Some(600),
            running: true,
        }),
        &ws_sender(),
    );
    assert!(app.watchdog_enabled);
    assert!(app.watchdog_available);
    assert_eq!(app.watchdog_frequency_seconds, Some(600));
    assert!(app.watchdog_running);
}

#[test]
fn watchdog_status_distinguishes_off_for_session_from_not_configured() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: Some(session) },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            enabled: false,
            available: true,
            frequency_seconds: Some(600),
            running: false,
        }),
        &ws_sender(),
    );
    assert!(!app.watchdog_enabled);
    assert!(app.watchdog_available);
    assert!(!app.watchdog_running);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::WatchdogStatus {
            session_id: session,
            enabled: false,
            available: false,
            frequency_seconds: None,
            running: false,
        }),
        &ws_sender(),
    );
    assert!(!app.watchdog_enabled);
    assert!(!app.watchdog_available);
}

#[test]
fn project_compaction_settings_hydrate_for_the_active_session_only() {
    let mut app = App::new();
    let active = SessionId::new();
    let other = SessionId::new();
    app.active_session_id = Some(active);
    let sender = ws_sender();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ProjectCompactionSettings {
            session_id: other,
            model: Some("wrong/model".into()),
            context_limit: Some(10_000),
            session_model_context_window: Some(100_000),
            custom_prompt: false,
            settings_valid: true,
        }),
        &sender,
    );
    assert!(app.compaction_settings.is_none());

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ProjectCompactionSettings {
            session_id: active,
            model: Some("provider/compact-model".into()),
            context_limit: Some(40_000),
            session_model_context_window: None,
            custom_prompt: true,
            settings_valid: true,
        }),
        &sender,
    );
    assert_eq!(
        app.compaction_settings,
        Some(crate::telemetry::CompactionSettingsInfo {
            model: Some("provider/compact-model".into()),
            context_limit: Some(40_000),
            session_model_context_window: None,
            custom_prompt: true,
            settings_valid: true,
        })
    );
}
