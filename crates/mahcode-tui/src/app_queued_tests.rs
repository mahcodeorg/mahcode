//! Unit tests for queued messages: queueing while a turn runs, rendering
//! with a `[Queued]` badge, edit/delete via key, and auto-dispatch on turn
//! completion.
//!
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::*;

use crate::app::app_tests::{buf_text, char_key, enter, render_app, type_text, ws_sender};
use crate::{TranscriptItem, TuiWsSender, WsCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{SessionId, SessionStatus, SystemEvent};
use ratatui::layout::Rect;

fn backspace() -> KeyEvent {
    KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
}

fn x_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)
}

fn e_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE)
}

/// Subscribes the app to `session` and marks a turn as running.
fn running(session: SessionId) -> (App, SessionId) {
    let mut app = App::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.is_running = true;
    (app, session)
}

/// Inserts a rejected steer into the fallback queue, or sends normally while idle.
fn queue(app: &mut App, content: &str, sender: &TuiWsSender) {
    if app.is_running {
        let id = app.queued_next_id;
        app.queued_next_id = id.wrapping_add(1);
        app.queued_messages.push(QueuedMessage {
            id,
            content: content.to_string(),
            session_id: app.active_session_id.unwrap(),
        });
        app.transcript.push(TranscriptItem::QueuedUser {
            text: content.to_string(),
            id,
        });
    } else {
        type_text(app, content, sender);
        app.handle_key_event(enter(), sender);
    }
}

/// Asserts the channel carries exactly one `SendMessage` command and
/// returns it.
fn assert_queued_message_sent(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<WsCommand>,
    expected: &str,
) {
    let command = rx
        .try_recv()
        .expect("a SendMessage command should be dispatched");
    assert!(
        matches!(command, WsCommand::SendMessage { ref content, .. } if content == expected),
        "expected SendMessage of {expected:?}, got {command:?}"
    );
}

fn assert_queued_batch_sent(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<WsCommand>,
    expected: &[&str],
) {
    let command = rx.try_recv().expect("queued batch is dispatched");
    assert!(
        matches!(command, WsCommand::SendMessages { ref messages, .. }
        if messages.iter().map(|(_, content)| content.as_str()).collect::<Vec<_>>() == expected)
    );
}

#[test]
fn enter_steers_active_session_immediately() {
    let (mut app, session_id) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "please change direction", &sender);
    app.handle_key_event(enter(), &sender);

    let command = rx.try_recv().expect("steer should be sent immediately");
    let steer_id = match command {
        WsCommand::Steer {
            session_id: target,
            steer_id,
            content,
        } => {
            assert_eq!(target, session_id);
            assert_eq!(content, "please change direction");
            steer_id
        }
        other => panic!("expected steer, got {other:?}"),
    };
    assert!(app.input.is_empty());
    assert!(app.queued_messages.is_empty());
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::SteeringUser { id, text, accepted: false } if *id == steer_id && text == "please change direction")
    );
    assert!(app.is_running);
}

#[test]
fn multiple_enters_send_distinct_steers_in_order() {
    let (mut app, session_id) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    for text in ["first", "second"] {
        type_text(&mut app, text, &sender);
        app.handle_key_event(enter(), &sender);
        assert!(
            matches!(rx.try_recv(), Ok(WsCommand::Steer { session_id: id, content, .. }) if id == session_id && content == text)
        );
    }
    assert_eq!(app.steering_messages.len(), 2);
    assert!(app.queued_messages.is_empty());
}

#[test]
fn streamed_assistant_updates_stay_before_queued_messages() {
    let (mut app, session_id) = running(SessionId::new());
    queue(&mut app, "queued after this turn", &ws_sender());
    let message_id = mahcode_core::MessageId::new();
    let sender = ws_sender();

    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id,
            message_id,
            delta: "working".to_string(),
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: "current answer".to_string(),
        }),
        &sender,
    );

    let items = app.transcript.items();
    assert!(
        matches!(items[0], TranscriptItem::Assistant { ref content, .. } if content == "current answer")
    );
    assert!(
        matches!(items[1], TranscriptItem::QueuedUser { ref text, .. } if text == "queued after this turn")
    );
}

#[test]
fn message_is_sent_immediately_when_not_running() {
    let (mut app, _session) = running(SessionId::new());
    app.is_running = false;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "hello right now", &sender);

    assert!(app.queued_messages.is_empty());
    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::User(text) if text == "hello right now")
    );
    assert!(app.is_running);
    assert_queued_message_sent(&mut rx, "hello right now");
}

#[test]
fn queued_message_renders_with_queued_badge() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::QueuedUser {
        text: "do the thing".to_string(),
        id: 7,
    });
    let buf = render_app(&app, Rect::new(0, 0, 100, 20));
    let text = buf_text(&buf);
    assert!(text.contains("[Queued]"));
    assert!(text.contains("do the thing"));
    assert!(
        (0..buf.area().height).any(|y| {
            (0..buf.area().width).any(|x| {
                let cell = &buf[(x, y)];
                cell.symbol() == "│" && cell.bg == ratatui::style::Color::Rgb(18, 25, 31)
            })
        }),
        "queued cards have their own background color"
    );
}

#[test]
fn delete_focused_queued_message_with_x() {
    let (mut app, _session) = running(SessionId::new());
    queue(&mut app, "to be cancelled", &ws_sender());
    app.transcript.selected = Some(0);

    app.handle_key_event(x_key(), &ws_sender());

    assert_eq!(app.queued_messages.len(), 0);
    assert_eq!(app.transcript.items().len(), 0);
    assert_eq!(app.transcript.selected, None);
    assert_eq!(app.status_hint.as_deref(), Some("Queued message removed"));
}

#[test]
fn delete_focused_queued_message_with_backspace() {
    let (mut app, _session) = running(SessionId::new());
    queue(&mut app, "to be cancelled", &ws_sender());
    app.transcript.selected = Some(0);

    app.handle_key_event(backspace(), &ws_sender());

    assert_eq!(app.queued_messages.len(), 0);
    assert_eq!(app.transcript.items().len(), 0);
    assert_eq!(app.status_hint.as_deref(), Some("Queued message removed"));
}

#[test]
fn edit_focused_queued_message_with_e() {
    let (mut app, _session) = running(SessionId::new());
    queue(&mut app, "edit me please", &ws_sender());
    app.transcript.selected = Some(0);

    app.handle_key_event(e_key(), &ws_sender());

    assert_eq!(app.input.buffer, "edit me please");
    assert_eq!(app.input.cursor, "edit me please".len());
    assert_eq!(app.queued_messages.len(), 0);
    assert_eq!(app.transcript.items().len(), 0);
    assert_eq!(app.status_hint.as_deref(), Some("Editing queued message"));
}

#[test]
fn edit_focused_queued_message_with_enter() {
    let (mut app, _session) = running(SessionId::new());
    queue(&mut app, "edit me too", &ws_sender());
    app.transcript.selected = Some(0);

    app.handle_key_event(enter(), &ws_sender());

    // `Enter` pops the queued message back into the input buffer for editing
    // instead of submitting it right away.
    assert_eq!(app.input.buffer, "edit me too");
    assert_eq!(app.input.cursor, "edit me too".len());
    assert_eq!(app.queued_messages.len(), 0);
    assert_eq!(app.transcript.items().len(), 0);
    assert_eq!(app.status_hint.as_deref(), Some("Editing queued message"));
}

#[test]
fn keys_behave_normally_when_no_queued_message_selected() {
    let mut app = App::new();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    // `e` is an ordinary typing character when nothing is queued.
    app.handle_key_event(e_key(), &sender);
    assert_eq!(app.input.buffer, "e");
    // Backspace edits the input buffer.
    app.handle_key_event(backspace(), &sender);
    assert_eq!(app.input.buffer, "");
    // Enter on an empty buffer sends nothing.
    app.handle_key_event(enter(), &sender);
    assert!(app.transcript.items().is_empty());
    assert!(!app.is_running);
}

#[test]
fn turn_completed_waits_for_idle_then_dispatches_one_batch() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "first queued", &ws_sender());
    queue(&mut app, "second queued", &ws_sender());
    assert_eq!(app.queued_messages.len(), 2);

    // TurnCompleted finalizes transcript content but does not race the
    // subsequent Idle terminal event to dispatch the queue.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 42,
        }),
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 2);
    assert!(app.is_running);
    {
        let items = app.transcript.items();
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0], TranscriptItem::QueuedUser { .. }));
        assert!(matches!(&items[1], TranscriptItem::QueuedUser { .. }));
    }
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 0);
    assert!(app.is_running);
    let items = app.transcript.items();
    assert!(matches!(&items[0], TranscriptItem::User(text) if text == "first queued"));
    assert!(matches!(&items[1], TranscriptItem::User(text) if text == "second queued"));
    assert_queued_batch_sent(&mut rx, &["first queued", "second queued"]);

    // A duplicate terminal status cannot dispatch a second batch.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &sender,
    );
    assert!(matches!(
        rx.try_recv(),
        Err(tokio::sync::mpsc::error::TryRecvError::Empty)
    ));
    assert!(
        app.is_running,
        "a repeated Idle cannot stop a newly dispatched batch"
    );
}

#[test]
fn session_idle_dispatches_queued_message() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "queued while idle", &ws_sender());

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 3,
        }),
        &sender,
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &sender,
    );

    assert_eq!(app.queued_messages.len(), 0);
    assert!(app.is_running);
    assert_queued_batch_sent(&mut rx, &["queued while idle"]);
    let items = app.transcript.items();
    assert!(matches!(&items[0], TranscriptItem::User(text) if text == "queued while idle"));
}

#[test]
fn compact_while_running_stays_in_input_with_hint() {
    let (mut app, _) = running(SessionId::new());
    type_text(&mut app, "/compact", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert_eq!(app.input.buffer, "/compact");
    assert_eq!(
        app.status_hint.as_deref(),
        Some("Run /compact after generation finishes")
    );
    assert!(app.queued_messages.is_empty());
}

#[test]
fn rejected_steer_falls_back_to_editable_queued_message() {
    let (mut app, session) = running(SessionId::new());
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "please do this", &ws_sender());
    app.handle_key_event(enter(), &sender);
    let steer_id = match app.transcript.items()[0] {
        TranscriptItem::SteeringUser {
            id,
            accepted: false,
            ..
        } => id,
        ref other => panic!("expected pending steering card, got {other:?}"),
    };
    app.handle_server_message(
        WsServerMessage::SteerRejected {
            steer_id,
            reason: "turn finished".into(),
        },
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 1);
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::QueuedUser { text, .. } if text == "please do this")
    );
    assert_eq!(app.active_session_id, Some(session));
}

#[test]
fn rejected_steer_stays_queued_for_its_originating_session() {
    let (mut app, source_session) = running(SessionId::new());
    let other_session = SessionId::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "do not cross sessions", &ws_sender());
    app.handle_key_event(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        &sender,
    );
    assert!(matches!(rx.try_recv(), Ok(WsCommand::Steer { .. })));
    let steer_id = match app.transcript.items()[0] {
        TranscriptItem::SteeringUser { id, .. } => id,
        ref other => panic!("expected steering card, got {other:?}"),
    };

    // Simulate switching to another session and loading its transcript before
    // the original session's rejection response arrives.
    app.active_session_id = Some(other_session);
    app.transcript.clear();
    app.is_running = false;
    app.handle_server_message(
        WsServerMessage::SteerRejected {
            steer_id,
            reason: "turn finished".into(),
        },
        &sender,
    );
    assert!(
        app.queued_messages
            .iter()
            .any(|message| message.session_id == source_session)
    );
    assert!(!app.dispatch_next_queued(&sender));
    assert!(
        rx.try_recv().is_err(),
        "no message is sent to the other session"
    );

    app.active_session_id = Some(source_session);
    app.restore_queued_transcript(source_session);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::QueuedUser { text, .. }) if text == "do not cross sessions"
    ));
}

#[test]
fn accepted_steer_is_marked_in_transcript() {
    let (mut app, _) = running(SessionId::new());
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "steer request", &ws_sender());
    app.handle_key_event(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
        &sender,
    );
    let steer_id = match app.transcript.items()[0] {
        TranscriptItem::SteeringUser { id, .. } => id,
        ref other => panic!("expected steering card, got {other:?}"),
    };
    app.handle_server_message(WsServerMessage::SteerAccepted { steer_id }, &sender);
    assert!(matches!(
        app.transcript.items()[0],
        TranscriptItem::SteeringUser { accepted: true, .. }
    ));
    assert!(app.steering_messages.is_empty());
}

#[test]
fn error_terminal_event_dispatches_queued_batch_once() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    queue(&mut app, "queued after failure", &ws_sender());
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(session),
            message: "failed".into(),
        }),
        &sender,
    );
    assert!(app.is_running, "queue starts after the terminal failure");
    assert_queued_batch_sent(&mut rx, &["queued after failure"]);
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ErrorOccurred {
            session_id: Some(session),
            message: "duplicate".into(),
        }),
        &sender,
    );
    assert!(matches!(
        rx.try_recv(),
        Err(tokio::sync::mpsc::error::TryRecvError::Empty)
    ));
}

#[test]
fn queued_message_text_is_copyable() {
    use crate::clipboard::item_copy_text;
    let item = TranscriptItem::QueuedUser {
        text: "hello, world".to_string(),
        id: 3,
    };
    assert_eq!(item_copy_text(&item), "hello, world");
}

#[test]
fn char_key_types_normally_when_a_queued_message_is_focused_but_key_is_not_e_or_x() {
    let (mut app, _session) = running(SessionId::new());
    queue(&mut app, "queued", &ws_sender());
    app.transcript.selected = Some(0);

    app.handle_key_event(char_key('z'), &ws_sender());

    assert_eq!(app.input.buffer, "z");
    assert_eq!(app.queued_messages.len(), 1);
}

#[test]
fn pending_enter_steer_survives_history_reload_and_acceptance() {
    let (mut app, session_id) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "keep this instruction", &sender);
    app.handle_key_event(enter(), &sender);
    let steer_id = match rx.try_recv().unwrap() {
        WsCommand::Steer { steer_id, .. } => steer_id,
        other => panic!("expected steer, got {other:?}"),
    };

    app.transcript.clear();
    app.restore_queued_transcript(SessionId::new());
    assert!(
        app.transcript.items().is_empty(),
        "never restore into another session"
    );
    app.restore_queued_transcript(session_id);
    app.restore_queued_transcript(session_id);
    assert_eq!(app.transcript.items().len(), 1);
    app.handle_server_message(WsServerMessage::SteerAccepted { steer_id }, &sender);
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::SteeringUser { id, text, accepted: true } if *id == steer_id && text == "keep this instruction")
    );
}

#[test]
fn pending_enter_steer_survives_history_reload_and_rejection() {
    let (mut app, session_id) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    type_text(&mut app, "do this next", &sender);
    app.handle_key_event(enter(), &sender);
    let steer_id = match rx.try_recv().unwrap() {
        WsCommand::Steer { steer_id, .. } => steer_id,
        other => panic!("expected steer, got {other:?}"),
    };

    app.transcript.clear();
    app.restore_queued_transcript(session_id);
    app.handle_server_message(
        WsServerMessage::SteerRejected {
            steer_id,
            reason: "turn ended".into(),
        },
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 1);
    assert!(
        matches!(&app.transcript.items()[0], TranscriptItem::QueuedUser { text, .. } if text == "do this next")
    );
}

#[test]
fn esc_key_while_running_clears_steering_and_queued_messages() {
    let (mut app, session_id) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    app.queued_messages.push(QueuedMessage {
        id: 1,
        content: "queued item".into(),
        session_id,
    });
    app.steering_messages.push(SteeringMessage {
        id: mahcode_core::MessageId::new(),
        content: "steering item".into(),
        session_id,
    });

    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    app.handle_key_event(esc, &sender);

    assert!(!app.is_running, "is_running should be false after Esc");
    assert!(app.queued_messages.is_empty(), "queued_messages must be cleared on Esc");
    assert!(app.steering_messages.is_empty(), "steering_messages must be cleared on Esc");
    assert_eq!(app.abort_state, AbortState::Idle);

    let sent = rx.try_recv().expect("cancel command sent");
    assert!(matches!(sent, WsCommand::Cancel { session_id: id } if id == session_id));
}

#[test]
fn session_status_changed_faulted_enforces_is_running_false() {
    let (mut app, session_id) = running(SessionId::new());
    let sender = ws_sender();

    app.restore_parent_running_status(true);
    assert!(app.is_running);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Faulted,
        }),
        &sender,
    );

    assert!(!app.is_running, "is_running must be false when SessionStatus::Faulted");
    assert!(!app.remote_only_running);
}

#[test]
fn session_status_changed_completed_enforces_is_running_false() {
    let (mut app, session_id) = running(SessionId::new());
    let sender = ws_sender();

    app.restore_parent_running_status(true);
    assert!(app.is_running);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Completed,
        }),
        &sender,
    );

    assert!(!app.is_running, "is_running must be false when SessionStatus::Completed");
    assert!(!app.remote_only_running);
}
