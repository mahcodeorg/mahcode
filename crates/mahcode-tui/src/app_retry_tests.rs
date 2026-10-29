//! Provider retry event handling and presentation tests.

use super::app_tests::ws_sender;
use super::*;
use crate::{TranscriptItem, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent};

#[test]
fn provider_retry_discards_partial_attempt_and_clears_on_next_content() {
    let mut app = App::new();
    let session = SessionId::new();
    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "old reasoning".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "partial answer".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ToolStarted {
            session_id: session,
            message_id,
            call_id: "old-call".into(),
            tool_name: "read".into(),
            arguments: None,
        }),
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ProviderRetry {
            session_id: session,
            message_id,
            attempt: 2,
            max_retries: 5,
            error: "connection reset".into(),
            retry_in_seconds: 8,
        }),
        &ws_sender(),
    );

    let pending = app
        .pending_assistant
        .as_ref()
        .expect("attempt remains tracked");
    assert_eq!(pending.message_id, message_id);
    assert!(pending.content.is_empty());
    assert!(pending.thinking.is_none());
    assert!(pending.tools.is_empty());
    assert!(app.is_running);
    let retry = app.provider_retry.as_ref().expect("retry notice is active");
    assert_eq!(retry.attempt, 2);
    assert_eq!(retry.max_retries, 5);
    assert_eq!(retry.seconds_remaining(), 8);
    assert!(matches!(
        app.transcript.items()[pending.transcript_index],
        TranscriptItem::Assistant { ref content, thinking: None, ref tools, .. }
            if content.is_empty() && tools.is_empty()
    ));

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "fresh answer".into(),
        }),
        &ws_sender(),
    );
    assert!(app.provider_retry.is_none());
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().content,
        "fresh answer"
    );
}

#[test]
fn provider_retry_state_clears_on_idle_terminal_error_and_session_switch() {
    let mut app = App::new();
    let session = SessionId::new();
    let retry_event = || SystemEvent::ProviderRetry {
        session_id: session,
        message_id: MessageId::new(),
        attempt: 1,
        max_retries: 3,
        error: "connection timed out".into(),
        retry_in_seconds: 5,
    };
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.handle_server_message(WsServerMessage::Event(retry_event()), &ws_sender());
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &ws_sender(),
    );
    assert!(app.provider_retry.is_none());

    app.handle_server_message(WsServerMessage::Event(retry_event()), &ws_sender());
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(session),
            message: "terminal failure".into(),
        }),
        &ws_sender(),
    );
    assert!(app.provider_retry.is_none());

    app.handle_server_message(WsServerMessage::Event(retry_event()), &ws_sender());
    app.pending_session_switch = Some(SessionId::new());
    app.tick();
    assert!(app.provider_retry.is_none());

    app.pending_session_switch = None;
    app.handle_server_message(WsServerMessage::Event(retry_event()), &ws_sender());
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(SessionId::new()),
        },
        &ws_sender(),
    );
    assert!(app.provider_retry.is_none());
}
