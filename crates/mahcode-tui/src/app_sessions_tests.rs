//! Tests for session lifecycle: subscribing, switching, lazy creation on the
//! first message, and session status / rename handling.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::app_tests::{enter, type_text, ws_sender};
use super::*;

use crate::{TuiModal, TuiWsSender, WsCommand, WsServerMessage};
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent};

#[test]
fn subscribed_message_marks_connection() {
    let mut app = App::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: None },
        &ws_sender(),
    );
    assert!(app.connected);

    app.handle_server_message(
        WsServerMessage::Error {
            message: "boom".to_string(),
        },
        &ws_sender(),
    );
    assert!(!app.connected);

    app.handle_server_message(WsServerMessage::Pong, &ws_sender());
    assert!(app.connected);
}

#[test]
fn subscribed_message_preserves_existing_session_id_on_none() {
    let mut app = App::new();
    let id1 = SessionId::new();
    let id2 = SessionId::new();

    // 1. Initial subscription with Some(id1)
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(id1),
        },
        &ws_sender(),
    );
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id1));

    // 2. Subsequent subscription with None does NOT overwrite active_session_id
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: None },
        &ws_sender(),
    );
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id1));

    // 3. Stale or late Subscribed ack for another session does NOT overwrite an
    // already-selected active_session_id.
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(id2),
        },
        &ws_sender(),
    );
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id1));
}

#[test]
fn enter_dispatches_send_message_to_ws_sender() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_session_id = Some(SessionId::new());

    type_text(&mut app, "hello, world", &sender);
    app.handle_key_event(enter(), &sender);

    // Echoed locally as a user message...
    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(app.transcript.items().last(), Some(TranscriptItem::User(content)) if content == "hello, world")
    );
    // ...and dispatched to the daemon over the WebSocket.
    let command = rx
        .try_recv()
        .expect("a SendMessage command should be dispatched");
    assert!(
        matches!(command, WsCommand::SendMessage { session_id: _, content, .. } if content == "hello, world")
    );
    assert!(app.input.is_empty());
}

#[test]
fn enter_without_active_session_creates_lazy_session() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    // No active session: entering a message allocates a fresh session id and
    // sends it so the server can lazily create the session.
    assert!(app.active_session_id.is_none());

    type_text(&mut app, "hello", &sender);
    app.handle_key_event(enter(), &sender);

    assert_eq!(app.transcript.items().len(), 1);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::User(content)) if content == "hello"
    ));
    // A SendMessage was dispatched with a freshly allocated session id.
    assert!(app.active_session_id.is_some());
    let sent = rx.try_recv().expect("a message was sent");
    assert!(matches!(
        sent,
        WsCommand::SendMessage { session_id, .. }
            if session_id == app.active_session_id.unwrap()
    ));
}

#[test]
fn global_error_surfaces_without_active_session() {
    let mut app = App::new();

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: None,
            message: "daemon down".to_string(),
        }),
        &ws_sender(),
    );

    match app.transcript.items().last() {
        Some(TranscriptItem::System(text)) => assert_eq!(text, "Error: daemon down"),
        other => panic!("expected system error item, got {other:?}"),
    }
}

#[test]
fn events_for_other_sessions_are_ignored() {
    let mut app = App::new();
    let active = SessionId::new();
    let other = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(active),
        },
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: other,
            message_id: MessageId::new(),
            delta: "leak".into(),
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(other),
            message: "leak error".into(),
        }),
        &ws_sender(),
    );

    assert!(app.transcript.items().is_empty());
    assert!(app.pending_assistant.is_none());
}

#[test]
fn session_status_changed_idle_stops_running() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.is_running = true;
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 0,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &ws_sender(),
    );
    assert!(!app.is_running);
}

#[test]
fn session_status_changed_running_keeps_running() {
    let mut app = App::new();
    app.is_running = true;
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: SessionId::new(),
            status: SessionStatus::Running,
        }),
        &ws_sender(),
    );
    assert!(app.is_running);
}

#[test]
fn session_renamed_updates_title_and_available_sessions() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.available_sessions.push(crate::modals::SessionSummary {
        id: session,
        title: "Old Title".to_string(),
        project: "~/work/mahcode".to_string(),
        status: "idle".to_string(),
    });

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionRenamed {
            session_id: session,
            title: "New Title".to_string(),
        }),
        &ws_sender(),
    );

    assert_eq!(app.session_title, "New Title");
    assert_eq!(
        app.available_sessions
            .iter()
            .find(|s| s.id == session)
            .map(|s| s.title.as_str()),
        Some("New Title")
    );
}

#[cfg(test)]
mod ctrl_r_rename {
    use super::*;

    #[test]
    fn ctrl_r_opens_rename_question_modal() {
        let (_tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sender = TuiWsSender::test_new(_tx);
        let mut app = App::new();
        app.session_title = "Current Title".to_string();

        app.handle_key_event(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('r'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
            &sender,
        );

        assert!(matches!(
            app.active_modal,
            Some(TuiModal::Question(ref q)) if q.title == "Rename session"
        ));
        assert_eq!(
            app.active_modal.as_ref().and_then(|m| match m {
                TuiModal::Question(q) => Some(q.buffer.clone()),
                _ => None,
            }),
            Some("Current Title".to_string())
        );
    }

    #[test]
    fn rename_question_submit_updates_title() {
        let (_tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sender = TuiWsSender::test_new(_tx);
        let mut app = App::new();
        app.session_title = "Current Title".to_string();
        app.handle_key_event(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char('r'),
                crossterm::event::KeyModifiers::CONTROL,
            ),
            &sender,
        );
        // Clear the prefilled buffer, type the new title, then submit.
        if let Some(TuiModal::Question(q)) = app.active_modal.as_mut() {
            q.buffer.clear();
            q.cursor = 0;
        }
        type_text(&mut app, "Renamed Title", &sender);
        app.handle_key_event(enter(), &sender);

        assert_eq!(app.active_modal, None);
        assert_eq!(app.session_title, "Renamed Title");
    }
}
