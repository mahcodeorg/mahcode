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

/// Types `content` into the input bar and submits it with Enter.
fn queue(app: &mut App, content: &str, sender: &TuiWsSender) {
    type_text(app, content, sender);
    app.handle_key_event(enter(), sender);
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

#[test]
fn enter_queues_message_while_turn_is_running() {
    let (mut app, _session) = running(SessionId::new());

    queue(&mut app, "queued message one", &ws_sender());

    // The input buffer is cleared cleanly and nothing is sent over the wire
    // yet — the message only sits in the queue.
    assert!(app.input.is_empty());
    assert_eq!(app.queued_messages.len(), 1);
    assert_eq!(app.queued_messages[0].content, "queued message one");
    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(app.transcript.items()[0], TranscriptItem::QueuedUser { ref text, .. } if text == "queued message one")
    );
    assert!(app.is_running);
}

#[test]
fn multiple_messages_can_be_queued_while_running() {
    let (mut app, _session) = running(SessionId::new());

    for content in ["first", "second", "third", "fourth"] {
        queue(&mut app, content, &ws_sender());
    }

    assert_eq!(app.queued_messages.len(), 4);
    assert_eq!(
        app.queued_messages
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "third", "fourth"]
    );
    assert!(app.input.is_empty());
    assert_eq!(app.transcript.items().len(), 4);
    assert!(
        app.transcript
            .items()
            .iter()
            .all(|item| matches!(item, TranscriptItem::QueuedUser { .. }))
    );
    assert!(app.is_running);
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
fn turn_completed_dispatches_next_queued_message_and_stays_running() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "first queued", &ws_sender());
    queue(&mut app, "second queued", &ws_sender());
    assert_eq!(app.queued_messages.len(), 2);

    // First turn completed: the next queued message is dispatched and the
    // app stays running until the queue is drained.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 42,
        }),
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 1);
    assert!(app.is_running);
    {
        let items = app.transcript.items();
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[0], TranscriptItem::User(text) if text == "first queued"));
        assert!(matches!(&items[1], TranscriptItem::QueuedUser { .. }));
    }
    assert_queued_message_sent(&mut rx, "first queued");
}

#[test]
fn turn_completed_drains_queue_and_stops_running() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "first queued", &ws_sender());
    queue(&mut app, "second queued", &ws_sender());

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 42,
        }),
        &sender,
    );
    assert!(app.is_running);
    assert_queued_message_sent(&mut rx, "first queued");

    // Second turn completed: the last queued message is dispatched and a
    // new turn starts for it, so the app stays running.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 7,
        }),
        &sender,
    );
    assert_eq!(app.queued_messages.len(), 0);
    assert!(app.is_running);
    let items = app.transcript.items();
    assert!(matches!(&items[1], TranscriptItem::User(text) if text == "second queued"));
    assert_queued_message_sent(&mut rx, "second queued");

    // With the queue drained, the next completion stops the animation.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 0,
        }),
        &sender,
    );
    assert!(!app.is_running);
}

#[test]
fn session_idle_dispatches_queued_message() {
    let (mut app, session) = running(SessionId::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);

    queue(&mut app, "queued while idle", &ws_sender());

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: session,
            status: SessionStatus::Idle,
        }),
        &sender,
    );

    assert_eq!(app.queued_messages.len(), 0);
    assert!(app.is_running);
    assert_queued_message_sent(&mut rx, "queued while idle");
    let items = app.transcript.items();
    assert!(matches!(&items[0], TranscriptItem::User(text) if text == "queued while idle"));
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
