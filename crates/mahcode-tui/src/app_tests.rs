//! Unit tests for the full-screen application loop.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::*;

use crate::modals::model_picker_rows;
use crate::{QuestionState, TuiModal, TranscriptItem, WsCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{MessageId, SessionId, SystemEvent};
use ratatui::{backend::TestBackend, buffer::Buffer, layout::Rect};
use ratatui::Terminal;

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    TuiWsSender::test_new(tx)
}

fn esc() -> KeyEvent {
    KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
}

fn char_key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn enter() -> KeyEvent {
    KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
}

fn tab() -> KeyEvent {
    KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
}

fn up() -> KeyEvent {
    KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)
}

fn down() -> KeyEvent {
    KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)
}

fn backspace_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
}

/// Types `text` into the app's input bar, one char at a time.
fn type_text(app: &mut App, text: &str, ws_sender: &TuiWsSender) {
    for c in text.chars() {
        app.handle_key_event(char_key(c), ws_sender);
    }
}

fn render_app(app: &App, area: Rect) -> Buffer {
    let backend = TestBackend::new(area.width, area.height);
    let mut terminal = Terminal::new(backend).expect("test terminal creates");
    terminal
        .draw(|frame| app.render(frame))
        .expect("test render completes");
    terminal.backend().buffer().clone()
}

fn buf_text(buf: &Buffer) -> String {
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
    assert!(app.overseer_runs.is_empty());
    assert_eq!(app.active_model, Some("claude-3-7-sonnet".to_string()));
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
}

#[test]
fn double_esc_drives_abort_state_machine() {
    let mut app = App::new();
    assert_eq!(app.abort_state, AbortState::Idle);

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Armed);

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Aborted);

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

    app.handle_key_event(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE), &ws_sender());
    assert_eq!(app.input.buffer, "a");
}

#[test]
fn subscribed_message_marks_connection() {
    let mut app = App::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: None });
    assert!(app.connected);

    app.handle_server_message(WsServerMessage::Error {
        message: "boom".to_string(),
    });
    assert!(!app.connected);

    app.handle_server_message(WsServerMessage::Pong);
    assert!(app.connected);
}

#[test]
fn subscribed_message_preserves_existing_session_id_on_none() {
    let mut app = App::new();
    let id1 = SessionId::new();
    let id2 = SessionId::new();

    // 1. Initial subscription with Some(id1)
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(id1) });
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id1));

    // 2. Subsequent subscription with None does NOT overwrite active_session_id
    app.handle_server_message(WsServerMessage::Subscribed { session_id: None });
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id1));

    // 3. Subsequent subscription with Some(id2) updates active_session_id
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(id2) });
    assert!(app.connected);
    assert_eq!(app.active_session_id, Some(id2));
}

#[test]
fn server_events_track_subagents() {
    let mut app = App::new();
    let parent = SessionId::new();
    let child = SessionId::new();

    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(parent) });

    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: child,
        agent: "rust-coder".to_string(),
    }));
    assert_eq!(app.subagents.len(), 1);
    assert_eq!(app.subagents[0].session_id, child);
    assert_eq!(app.subagents[0].agent, "rust-coder");
    assert_eq!(app.subagents[0].status, "running");

    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: child,
        success: true,
    }));
    assert_eq!(app.subagents[0].status, "completed");

    let failing = SessionId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: failing,
        agent: "frontend-coder".to_string(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: failing,
        success: false,
    }));
    assert_eq!(app.subagents.len(), 2);
    assert_eq!(app.subagents[1].status, "failed");

    // Unknown child session is a no-op.
    app.handle_server_message(WsServerMessage::Event(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: SessionId::new(),
        success: true,
    }));
    assert_eq!(app.subagents.len(), 2);
}

#[test]
fn server_events_track_overseer_runs() {
    let mut app = App::new();
    let session = SessionId::new();

    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    app.handle_server_message(WsServerMessage::Event(SystemEvent::OverseerRunCompleted {
        session_id: session,
        recipe: "watcher".to_string(),
        action_taken: "send_message (poke)".to_string(),
        duration_ms: 420,
    }));
    assert_eq!(app.overseer_runs.len(), 1);
    assert_eq!(app.overseer_runs[0].session_id, session);
    assert_eq!(app.overseer_runs[0].recipe, "watcher");
    assert_eq!(app.overseer_runs[0].duration_ms, 420);
}

#[test]
fn unknown_server_messages_are_no_ops() {
    let mut app = App::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: None });
    assert!(app.connected);

    app.handle_server_message(WsServerMessage::Event(SystemEvent::SessionCreated {
        session_id: SessionId::new(),
    }));
    assert!(app.connected);
    assert!(app.subagents.is_empty());
}

#[test]
fn help_modal_opens_and_closes() {
    let mut app = App::new();
    app.handle_key_event(char_key('?'), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Help)));

    app.handle_key_event(esc(), &ws_sender());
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
fn question_modal_accepts_write_in_buffer() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Question(QuestionState::single(
        "Pick a theme",
        "Theme:",
        vec!["light".to_string(), "dark".to_string()],
    )));

    app.handle_key_event(char_key('d'), &ws_sender());
    app.handle_key_event(char_key('a'), &ws_sender());
    app.handle_key_event(char_key('r'), &ws_sender());
    if let Some(TuiModal::Question(q)) = &app.active_modal {
        assert_eq!(q.buffer, "dar");
    } else {
        panic!("expected a question modal");
    }

    app.handle_key_event(
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        &ws_sender(),
    );
    if let Some(TuiModal::Question(q)) = &app.active_modal {
        assert_eq!(q.buffer, "da");
    }

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.active_modal, None);
}

#[test]
fn keys_are_consumed_by_modal_instead_of_abort_or_input() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Help);

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.abort_state, AbortState::Idle); // ESC closed modal, no abort
    assert_eq!(app.active_modal, None);

    app.active_modal = Some(TuiModal::Help);
    app.handle_key_event(char_key('x'), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Help))); // input ignored
    assert!(app.input.is_empty());
}

#[test]
fn render_draws_header_and_input_without_panicking() {
    let mut app = App::new();
    app.cwd = "/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    // Hide the blinking cursor so the placeholder is fully visible.
    app.input.tick = 8;
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);

    assert!(text.contains("○ Disconnected"));
    assert!(text.contains("Model: claude-3-7-sonnet"));
    assert!(text.contains("Overseer: idle"));
    assert!(text.contains("Type a message..."));
    assert!(text.contains("/work/mahcode:main"));
    assert!(text.contains("0.0K (0%)"));
    assert!(text.contains("Mahcode-Coder · WireLLM: Main · high"));
    assert!(text.contains("?: help"));
    assert!(text.contains("tab: side panel"));
}

#[test]
fn status_line_shows_cwd_branch_and_token_metric() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "feature-input-box".to_string();
    app.context_tokens_used = 33_500;
    app.context_tokens_limit = 1_000_000;
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);

    assert!(text.contains("/Users/nc/work/mahcode:feature-input-box"));
    assert!(text.contains("33.5K (3%)"));
    assert!(text.contains("ctrl+p commands"));
    assert!(text.contains("?: help"));
    assert!(text.contains("tab: side panel"));
}

#[test]
fn status_line_shows_abort_message_instead_of_cwd() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Press ESC again to abort"));
    assert!(!text.contains("/Users/nc/work/mahcode:main"));

    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    assert!(buf_text(&buf).contains("Run aborted"));
}

#[test]
fn tick_toggles_input_cursor_blink() {
    let mut app = App::new();
    app.handle_key_event(char_key('a'), &ws_sender());
    assert!(app.input.cursor_visible());

    for _ in 0..8 {
        app.tick();
    }
    assert!(!app.input.cursor_visible());

    for _ in 0..8 {
        app.tick();
    }
    assert!(app.input.cursor_visible());
}

#[test]
fn render_shows_agent_model_reasoning_subline() {
    let mut app = App::new();
    app.input.model_label = "claude-3-7-sonnet".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Mahcode-Coder · claude-3-7-sonnet · high"));
}

#[test]
fn render_shows_connected_chip_after_subscribed() {
    let mut app = App::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: None });
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("● Connected"));
}

#[test]
fn render_shows_transcript_items() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::User("ping".to_string()));
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("ping"));
    assert!(text.contains("You"));
}

#[test]
fn render_shows_side_drawer() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Telemetry"));

    app.subagents.push(SubagentInfo {
        session_id: SessionId::new(),
        agent: "rust-coder".to_string(),
        status: "running".to_string(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Subagent 0"));
    assert!(buf_text(&buf).contains("rust-coder — running"));

    app.overseer_runs.push(OverseerRunInfo {
        session_id: SessionId::new(),
        recipe: "watcher".to_string(),
        action_taken: "poke".to_string(),
        duration_ms: 100,
    });
    app.side_panel = SidePanelMode::Overseer(Some(0));
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Overseer"));
    assert!(buf_text(&buf).contains("watcher"));
}

#[test]
fn render_draws_active_modal_overlay() {
    let mut app = App::new();
    app.handle_key_event(char_key('?'), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 80, 24));
    assert!(buf_text(&buf).contains("Keybindings"));
}

#[test]
fn render_shows_abort_status_line() {
    let mut app = App::new();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Press ESC again to abort"));

    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Run aborted"));
}

#[test]
fn app_is_cloneable() {
    let mut app = App::new();
    app.handle_key_event(char_key('?'), &ws_sender());
    app.handle_server_message(WsServerMessage::Subscribed { session_id: None });

    let clone = app.clone();
    assert!(matches!(clone.active_modal, Some(TuiModal::Help)));
    assert!(clone.connected);
}

#[test]
fn slash_model_opens_model_picker() {
    let mut app = App::new();
    type_text(&mut app, "/model", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
    // The input bar is cleared once the command is consumed.
    assert!(app.input.is_empty());
}

#[test]
fn slash_models_plural_opens_model_picker() {
    let mut app = App::new();
    type_text(&mut app, "/models", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
}

#[test]
fn slash_sessions_and_overseer_open_modals() {
    let mut app = App::new();
    type_text(&mut app, "/sessions", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Sessions)));
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());

    app.handle_key_event(esc(), &ws_sender());
    assert_eq!(app.active_modal, None);

    type_text(&mut app, "/overseer", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Overseer)));
}

#[test]
fn slash_help_opens_help_modal() {
    let mut app = App::new();
    type_text(&mut app, "/help", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::Help)));
    // ? still opens help as well.
    app.handle_key_event(esc(), &ws_sender());
    app.handle_key_event(char_key('?'), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Help)));
}

#[test]
fn slash_clear_empties_transcript() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::User("stale message".to_string()));
    assert_eq!(app.transcript.items().len(), 1);

    type_text(&mut app, "/clear", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(app.transcript.items().is_empty());
}

#[test]
fn unknown_slash_command_pushes_hint() {
    let mut app = App::new();
    type_text(&mut app, "/boggle", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(app.transcript.items().last(), Some(TranscriptItem::System(hint)) if hint == "Unknown command '/boggle'. Type /help for available commands.")
    );
    // The offending text is not echoed as a user message.
    assert!(
        !app
            .transcript
            .items()
            .iter()
            .any(|item| matches!(item, TranscriptItem::User(c) if c == "/boggle"))
    );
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
    let command = rx.try_recv().expect("a SendMessage command should be dispatched");
    assert!(
        matches!(command, WsCommand::SendMessage { session_id: _, content } if content == "hello, world")
    );
    assert!(app.input.is_empty());
}

#[test]
fn enter_without_active_session_does_not_send() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    // No active session: the message is echoed locally but never sent.

    type_text(&mut app, "hello", &sender);
    app.handle_key_event(enter(), &sender);

    assert_eq!(app.transcript.items().len(), 1);
    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::User(content)) if content == "hello"
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn slash_command_without_session_still_opens_modal() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();

    type_text(&mut app, "/model", &sender);
    app.handle_key_event(enter(), &sender);

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
}

#[test]
fn modal_navigates_and_selects_model() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);

    // Up from the top stays at the top.
    app.handle_key_event(up(), &sender);
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(down(), &sender);
    app.handle_key_event(down(), &sender);
    assert_eq!(app.modal_selected, 2);

    app.handle_key_event(up(), &sender);
    assert_eq!(app.modal_selected, 1);

    // Enter selects the highlighted model and closes the modal.
    app.handle_key_event(enter(), &sender);
    assert_eq!(app.active_model, Some("claude-3-5-sonnet".to_string()));
    assert_eq!(app.active_modal, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
}

#[test]
fn modal_down_is_capped_at_items_length() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);

    // Well past the bottom: selected stops at the number of rows, never
    // panicking even though that index is out of range for `.get()`.
    for _ in 0..100 {
        app.handle_key_event(down(), &sender);
    }
    assert_eq!(app.modal_selected, model_picker_rows().len());

    // Walking back into range still works (saturating at zero).
    for _ in 0..10 {
        app.handle_key_event(up(), &sender);
    }
    assert_eq!(app.modal_selected, 0);

    // Down once and Enter selects the second row.
    app.handle_key_event(down(), &sender);
    app.handle_key_event(enter(), &sender);
    assert_eq!(app.active_model, Some("claude-3-5-sonnet".to_string()));
    assert_eq!(app.active_modal, None);

    // Reopen with an out-of-range selection: Enter selects nothing.
    app.active_modal = Some(TuiModal::ModelPicker);
    app.modal_selected = model_picker_rows().len();
    app.handle_key_event(enter(), &sender);
    assert_eq!(app.active_model, Some("claude-3-5-sonnet".to_string()));
    assert_eq!(app.active_modal, None);
}

#[test]
fn modal_esc_closes_and_resets_selection_and_filter() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);
    app.modal_selected = 5;
    app.modal_filter = "claude".to_string();

    app.handle_key_event(esc(), &sender);

    assert_eq!(app.active_modal, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
}

#[test]
fn modal_filter_typing_and_backspace() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);

    app.handle_key_event(char_key('g'), &sender);
    app.handle_key_event(char_key('p'), &sender);
    assert_eq!(app.modal_filter, "gp");
    // Typing into the filter resets the selection.
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(backspace_key(), &sender);
    assert_eq!(app.modal_filter, "g");
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(backspace_key(), &sender);
    assert_eq!(app.modal_filter, "");
}

#[test]
fn thinking_delta_streams_thinking_trace() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    let message_id = MessageId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ThinkingDelta {
        session_id: session,
        message_id,
        delta: "let me ".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ThinkingDelta {
        session_id: session,
        message_id,
        delta: "think".into(),
    }));

    // The in-progress turn is tracked and streamed into the transcript.
    let pending = app.pending_assistant.expect("pending assistant is tracked");
    assert_eq!(pending.message_id, message_id);
    let thinking = pending.thinking.expect("thinking state was created");
    assert!(thinking.is_active);
    assert_eq!(thinking.thinking, "let me think");

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant { thinking: Some(_), .. } => {}
        other => panic!("expected assistant item with thinking, got {other:?}"),
    }
}

#[test]
fn token_delta_streams_content_without_thinking() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    let message_id = MessageId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::TokenDelta {
        session_id: session,
        message_id,
        delta: "Hello ".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::TokenDelta {
        session_id: session,
        message_id,
        delta: "world".into(),
    }));

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant {
            content,
            thinking,
            tools,
        } => {
            assert_eq!(content, "Hello world");
            assert!(thinking.is_none());
            assert!(tools.is_empty());
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn tool_started_renders_running_tool_card() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    let message_id = MessageId::new();
    let call_id = "call_read_1".to_string();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolStarted {
        session_id: session,
        message_id,
        call_id: call_id.clone(),
        tool_name: "read".into(),
    }));

    assert!(app.pending_assistant.is_some());
    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool_name, "read");
            assert_eq!(tools[0].status_chip_text(), "⟳");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn tool_completed_marks_tool_card() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    let message_id = MessageId::new();
    let call_id = "call_read_1".to_string();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolStarted {
        session_id: session,
        message_id,
        call_id: call_id.clone(),
        tool_name: "read".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolCompleted {
        session_id: session,
        message_id,
        call_id,
        is_error: false,
    }));

    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 1);
            assert!(!tools[0].is_error);
        }
        other => panic!("expected assistant item, got {other:?}"),
    }

    // An error result flips the error chip.
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolStarted {
        session_id: session,
        message_id,
        call_id: "call_bad".to_string(),
        tool_name: "shell".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolCompleted {
        session_id: session,
        message_id,
        call_id: "call_bad".to_string(),
        is_error: true,
    }));
    match &app.transcript.items()[0] {
        TranscriptItem::Assistant { tools, .. } => {
            assert_eq!(tools.len(), 2);
            assert!(tools[1].is_error);
            assert_eq!(tools[1].status_chip_text(), "✗ 1");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
}

#[test]
fn turn_completed_pushes_finalized_assistant_message() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    let message_id = MessageId::new();
    let call_id = "call_1".to_string();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ThinkingDelta {
        session_id: session,
        message_id,
        delta: "planning the edit".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::TokenDelta {
        session_id: session,
        message_id,
        delta: "Done.".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolStarted {
        session_id: session,
        message_id,
        call_id: call_id.clone(),
        tool_name: "edit".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ToolCompleted {
        session_id: session,
        message_id,
        call_id,
        is_error: false,
    }));

    app.handle_server_message(WsServerMessage::Event(SystemEvent::TurnCompleted {
        session_id: session,
        message_count: 4,
    }));

    let items = app.transcript.items();
    assert_eq!(items.len(), 1);
    match &items[0] {
        TranscriptItem::Assistant {
            content,
            thinking,
            tools,
        } => {
            assert_eq!(content, "Done.");
            let thinking = thinking.as_ref().expect("thinking was finalized");
            assert!(!thinking.is_active);
            assert_eq!(thinking.thinking, "planning the edit");
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].tool_name, "edit");
        }
        other => panic!("expected assistant item, got {other:?}"),
    }
    assert!(app.pending_assistant.is_none());
}

#[test]
fn turn_completed_with_no_pending_turn_is_no_op() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    app.handle_server_message(WsServerMessage::Event(SystemEvent::TurnCompleted {
        session_id: session,
        message_count: 0,
    }));

    assert!(app.transcript.items().is_empty());
    assert!(app.pending_assistant.is_none());
}

#[test]
fn error_occurred_pushes_system_message() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) });

    app.handle_server_message(WsServerMessage::Event(SystemEvent::ErrorOccurred {
        session_id: Some(session),
        message: "boom".to_string(),
    }));

    match app.transcript.items().last() {
        Some(TranscriptItem::System(text)) => assert_eq!(text, "Error: boom"),
        other => panic!("expected system error item, got {other:?}"),
    }
}

#[test]
fn global_error_surfaces_without_active_session() {
    let mut app = App::new();

    app.handle_server_message(WsServerMessage::Event(SystemEvent::ErrorOccurred {
        session_id: None,
        message: "daemon down".to_string(),
    }));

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
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(active) });

    app.handle_server_message(WsServerMessage::Event(SystemEvent::ThinkingDelta {
        session_id: other,
        message_id: MessageId::new(),
        delta: "leak".into(),
    }));
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ErrorOccurred {
        session_id: Some(other),
        message: "leak error".into(),
    }));

    assert!(app.transcript.items().is_empty());
    assert!(app.pending_assistant.is_none());
}
