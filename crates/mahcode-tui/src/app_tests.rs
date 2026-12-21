//! Unit tests for the full-screen application loop.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::*;

use crate::{TranscriptItem, TuiModal};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{SessionId, SystemEvent, TokenUsage};
use ratatui::Terminal;
use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect};

pub(crate) fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

pub(crate) fn esc() -> KeyEvent {
    KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
}

pub(crate) fn char_key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

pub(crate) fn enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
}

pub(crate) fn tab() -> KeyEvent {
    KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
}

pub(crate) fn up() -> KeyEvent {
    KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)
}

pub(crate) fn down() -> KeyEvent {
    KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)
}

pub(crate) fn backspace_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
}

/// Types `text` into the app's input bar, one char at a time.
pub(crate) fn type_text(app: &mut App, text: &str, ws_sender: &TuiWsSender) {
    for c in text.chars() {
        app.handle_key_event(char_key(c), ws_sender);
    }
}

pub(crate) fn render_app(app: &App, area: Rect) -> Buffer {
    let backend = TestBackend::new(area.width, area.height);
    let mut terminal = Terminal::new(backend).expect("test terminal creates");
    terminal
        .draw(|frame| app.render(frame))
        .expect("test render completes");
    terminal.backend().buffer().clone()
}

pub(crate) fn buf_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
}

#[test]
fn app_new_defaults() {
    let app = App::new();
    assert_eq!(app.theme, TuiTheme::dark());
    assert!(app.transcript.items().is_empty());
    assert!(app.input.is_empty());
    assert_eq!(app.side_panel, SidePanelMode::None);
    assert_eq!(app.active_modal, None);
    assert_eq!(app.abort_state, AbortState::Idle);
    assert!(!app.connected);
    assert!(app.subagents.is_empty());
    assert_eq!(app.active_model, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
    assert!(!app.is_running);
    assert_eq!(app.animation_tick, 0);
    assert_eq!(app.session_title, "Interactive Session");
}

#[test]
fn esc_when_idle_stays_idle() {
    let mut app = App::new();
    assert_eq!(app.abort_state, AbortState::Idle);
    assert!(app.transcript.auto_scroll());

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Idle);

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Idle);
}

#[test]
fn enter_submits_input_as_user_message() {
    let mut app = App::new();
    for c in "hello world".chars() {
        app.handle_key_event(char_key(c), &ws_sender());
    }
    app.handle_key_event(enter(), &ws_sender());

    assert!(app.input.is_empty());
    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(app.transcript.items().last(), Some(TranscriptItem::User(content)) if content == "hello world")
    );
}

#[test]
fn backspace_edits_input_buffer() {
    let mut app = App::new();
    app.handle_key_event(char_key('a'), &ws_sender());
    app.handle_key_event(char_key('b'), &ws_sender());
    assert_eq!(app.input.buffer, "ab");

    app.handle_key_event(
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        &ws_sender(),
    );
    assert_eq!(app.input.buffer, "a");
}

#[test]
fn server_events_track_subagents() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();

    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(parent),
        },
        &ws_sender(),
    );

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            call_id: None,
            agent: "rust-coder".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].session_id, child);
    assert_eq!(app.subagents[0].agent, "rust-coder");
    assert_eq!(app.subagents[0].status, "running");

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
            summary: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents[0].status, "completed");

    let failing = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: failing,
            call_id: None,
            agent: "frontend-coder".to_string(),
            model_id: None,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: failing,
            success: false,
            summary: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents.len(), 2);
    assert_eq!(app.subagents[1].status, "failed");

    // Unknown child session is a no-op.
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: SessionId::new(),
            success: true,
            summary: None,
        }),
        &ws_sender(),
    );
    assert_eq!(app.subagents.len(), 2);
}

#[test]
fn unknown_server_messages_are_no_ops() {
    let mut app = App::new();
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: None },
        &ws_sender(),
    );
    assert!(app.connected);

    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::SessionCreated {
            session_id: SessionId::new(),
        }),
        &ws_sender(),
    );
    assert!(app.connected);
    assert!(app.subagents.is_empty());
}

#[test]
fn question_mark_types_into_input_buffer() {
    let mut app = App::new();
    app.handle_key_event(char_key('?'), &ws_sender());
    assert_eq!(app.input.buffer, "?");
    assert_eq!(app.active_modal, None);
    // Users can type full sentences containing question marks.
    type_text(&mut app, " what is this?", &ws_sender());
    assert_eq!(app.input.buffer, "? what is this?");
    assert_eq!(app.active_modal, None);
}

#[test]
fn tab_toggles_side_panel() {
    let mut app = App::new();
    app.handle_key_event(tab(), &ws_sender());
    assert_eq!(app.side_panel, SidePanelMode::Telemetry);
    app.handle_key_event(tab(), &ws_sender());
    assert_eq!(app.side_panel, SidePanelMode::None);
}

#[test]
fn step_progress_accumulates_token_usage() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );

    let usage = TokenUsage {
        input_tokens: 10_000,
        output_tokens: 4_000,
        reasoning_tokens: 1_000,
        cache_read_tokens: 500,
        cache_write_tokens: 250,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    };
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: session,
            step_index: 0,
            token_usage: usage,
            duration_ms: 42,
        }),
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: session,
            step_index: 1,
            token_usage: usage,
            duration_ms: 43,
        }),
        &ws_sender(),
    );

    assert_eq!(app.session_token_usage.input_tokens, 20_000);
    assert_eq!(app.session_token_usage.output_tokens, 8_000);
    assert_eq!(app.session_token_usage.reasoning_tokens, 2_000);
    assert_eq!(app.session_token_usage.cache_read_tokens, 1_000);
    assert_eq!(app.session_token_usage.cache_write_tokens, 500);
    assert_eq!(app.current_prompt_input_tokens, Some(10_000));
    // Without an explicitly selected model, do not infer a context limit.
    assert_eq!(app.token_metric(), "28.0K session");

    // Session usage is cumulative and is never presented as context-window occupancy.
    app.active_model = Some("gpt-4o".to_string());
    assert_eq!(app.token_metric(), "28.0K session");

    // With an unrecognized model, context limit cannot be detected: displays without percentage.
    app.active_model = Some("unknown-custom-model".to_string());
    assert_eq!(app.token_metric(), "28.0K session");

    // Step progress for another session never bleeds into this app's
    // accounting.
    let other = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: other,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 999_999,
                ..Default::default()
            },
            duration_ms: 0,
        }),
        &ws_sender(),
    );
    assert_eq!(app.session_token_usage.input_tokens, 20_000);
    assert_eq!(app.token_metric(), "28.0K session");
}

#[test]
fn app_is_cloneable() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Help);
    app.handle_server_message(
        WsServerMessage::Subscribed { session_id: None },
        &ws_sender(),
    );

    let clone = app.clone();
    assert!(matches!(clone.active_modal, Some(TuiModal::Help)));
    assert!(clone.connected);
}

#[test]
fn input_navigation_keys_move_cursor_and_delete_words() {
    let mut app = App::new();
    app.handle_paste("hello world");
    assert_eq!(app.input.cursor, 11);
    app.handle_key_event(
        KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        &ws_sender(),
    );
    assert_eq!(app.input.cursor, 10);
    app.handle_key_event(
        KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
        &ws_sender(),
    );
    assert_eq!(app.input.cursor, 11);
    app.handle_key_event(
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT),
        &ws_sender(),
    );
    assert_eq!(app.input.buffer, "hello ");
    app.handle_key_event(
        KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        &ws_sender(),
    );
    app.handle_key_event(
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::SUPER),
        &ws_sender(),
    );
    assert_eq!(app.input.buffer, "");
}

#[test]
fn up_and_down_rewind_composer_history_and_restore_draft() {
    let mut app = App::new();
    app.input.history = vec!["first prompt".into(), "second prompt".into()];
    app.input.buffer = "wip".into();
    app.input.cursor = 0;

    app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &ws_sender());
    assert_eq!(app.input.buffer, "second prompt");

    app.handle_key_event(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &ws_sender());
    assert_eq!(app.input.buffer, "first prompt");

    app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &ws_sender());
    assert_eq!(app.input.buffer, "second prompt");

    app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &ws_sender());
    assert_eq!(app.input.buffer, "wip");
    assert_eq!(app.input.history_index, None);
}

#[test]
fn switching_sessions_preserves_and_restores_composer_drafts() {
    let mut app = App::new();
    let s1 = SessionId::new();
    let s2 = SessionId::new();
    app.active_session_id = Some(s1);
    app.input.buffer = "draft for one".into();
    app.input.cursor = app.input.buffer.len();

    crate::app::app_sessions_sidebar::prepare_session_switch(&mut app, s2, "Session Two");
    assert_eq!(app.input.buffer, "");

    app.input.buffer = "draft for two".into();
    app.input.cursor = app.input.buffer.len();

    crate::app::app_sessions_sidebar::prepare_session_switch(&mut app, s1, "Session One");
    assert_eq!(app.input.buffer, "draft for one");

    crate::app::app_sessions_sidebar::prepare_session_switch(&mut app, s2, "Session Two");
    assert_eq!(app.input.buffer, "draft for two");
}

#[path = "app_watchdog_tests.rs"]
mod watchdog_tests;
