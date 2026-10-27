//! Unit tests for subagent delegation block inspection (`SidePanelMode::Subagent`).
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::app_tests::{char_key, enter, esc, render_app, tab, type_text, up, buf_text, ws_sender};
use super::App;
use crate::{SidePanelMode, SubagentInfo};
use mahcode_core::{SessionId, SystemEvent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use crate::WsServerMessage;

fn subagent_app() -> App {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Subagent(0);
    app.subagents.push(SubagentInfo {
        session_id: SessionId::new(),
        agent: "rust-coder".to_string(),
        status: "running".to_string(),
    });
    app
}

#[test]
fn subagent_inspection_renders_view_only_input() {
    let app = subagent_app();
    let buf = render_app(&app, Rect::new(0, 0, 80, 24));
    let text = buf_text(&buf);
    assert!(text.contains("[Subagent session: view-only]"));
}

#[test]
fn enter_does_not_send_a_message_in_subagent_view_only_mode() {
    let mut app = subagent_app();
    type_text(&mut app, "hello", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    // View-only: nothing typed, nothing sent to the child session.
    assert!(app.input.is_empty());
    assert!(app.transcript.items().is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn esc_returns_from_subagent_inspection_to_main_chat() {
    let mut app = subagent_app();

    app.handle_key_event(esc(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn tab_returns_from_subagent_inspection_to_main_chat() {
    let mut app = subagent_app();

    app.handle_key_event(tab(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn up_exits_subagent_inspection_when_scrolled_to_top() {
    let mut app = subagent_app();

    app.handle_key_event(up(), &ws_sender());

    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn typing_is_ignored_in_subagent_view_only_mode() {
    let mut app = subagent_app();

    app.handle_key_event(char_key('a'), &ws_sender());
    app.handle_key_event(char_key('b'), &ws_sender());

    assert!(app.input.is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn backspace_is_ignored_in_subagent_view_only_mode() {
    let mut app = subagent_app();
    let backspace = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);

    app.handle_key_event(backspace, &ws_sender());

    assert!(app.input.is_empty());
    assert_eq!(app.side_panel, SidePanelMode::Subagent(0));
}

#[test]
fn subagent_status_updates_on_completed_and_failed_events() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(parent) }, &ws_sender());
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: child,
        agent: "researcher".to_string(),
    }), &ws_sender());
    assert_eq!(app.subagents[0].status, "running");

    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: child,
        success: true,
    }), &ws_sender());
    assert_eq!(app.subagents[0].status, "completed");

    let failing = SessionId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: failing,
        agent: "frontend-coder".to_string(),
    }), &ws_sender());
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: failing,
        success: false,
    }), &ws_sender());
    assert_eq!(app.subagents[1].status, "failed");
}
