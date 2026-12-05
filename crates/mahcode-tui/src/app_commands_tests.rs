//! Tests for slash-command suggestions wired into [`App`].
//!
//! Shared helpers live in `app_tests.rs` and are re-exported here via
//! `pub(crate)`.

use super::CommandSuggestionState;
use super::app_tests::{buf_text, enter, esc, render_app, tab, type_text, up, ws_sender};
use crate::{App, TuiModal};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

#[test]
fn typing_slash_activates_suggestions() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());

    assert!(app.command_suggestions.active);
    assert_eq!(app.command_suggestions.matches.len(), 13);
    assert_eq!(app.command_suggestions.selected, 0);
    assert_eq!(app.command_suggestions.matches[0].command, "/model");
    assert_eq!(app.command_suggestions.matches[2].command, "/new");
    assert_eq!(app.command_suggestions.matches[3].command, "/rename");
    assert_eq!(app.command_suggestions.matches[4].command, "/delete");
    assert_eq!(app.command_suggestions.matches[6].command, "/handoff");
    assert_eq!(app.command_suggestions.matches[7].command, "/watchdog");
    assert_eq!(app.command_suggestions.matches[8].command, "/clear");
    assert_eq!(
        app.command_suggestions.matches[9].command,
        "/refresh-models"
    );
    assert_eq!(app.command_suggestions.matches[10].command, "/help");
    assert_eq!(app.command_suggestions.matches[11].command, "/exit");
    assert_eq!(app.command_suggestions.matches[12].command, "/navigation");
    assert!(
        app.command_suggestions
            .matches
            .iter()
            .all(|command| command.command != "/overseer")
    );
}

#[test]
fn watchdog_slash_command_dispatches_session_toggle_and_reports_usage() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = crate::TuiWsSender::test_new(tx);
    let session_id = mahcode_core::SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);

    type_text(&mut app, "/watchdog on", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(
        matches!(rx.try_recv(), Ok(crate::WsCommand::SetWatchdogEnabled { session_id: id, enabled: true }) if id == session_id)
    );
    assert!(
        matches!(app.transcript.items().last(), Some(crate::TranscriptItem::System(text)) if text == "Watchdog enable requested for this session.")
    );

    type_text(&mut app, "/watchdog off", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(
        matches!(rx.try_recv(), Ok(crate::WsCommand::SetWatchdogEnabled { session_id: id, enabled: false }) if id == session_id)
    );

    type_text(&mut app, "/watchdog maybe", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(rx.try_recv().is_err());
    assert!(
        matches!(app.transcript.items().last(), Some(crate::TranscriptItem::System(text)) if text == "Usage: /watchdog on|off (applies to this session; needs an enabled .mc/watchdog.md)")
    );
}

#[test]
fn slash_new_and_rename_execute_session_commands() {
    let mut app = App::new();
    let sid = mahcode_core::SessionId::new();
    app.active_session_id = Some(sid);
    app.transcript
        .push(crate::TranscriptItem::User("hello".to_string()));

    // `/rename` without args opens the Rename session modal.
    type_text(&mut app, "/rename", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::Question(_))));
    app.handle_key_event(esc(), &ws_sender());

    // `/rename <title>` renames the session directly and queues DB persistence.
    type_text(&mut app, "/rename My Renamed Session", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert_eq!(app.session_title, "My Renamed Session");
    assert_eq!(
        app.pending_session_rename,
        Some((sid, "My Renamed Session".to_string()))
    );

    // `/new` resets the transcript and starts a brand-new session.
    type_text(&mut app, "/new", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert_eq!(app.active_session_id, None);
    assert_eq!(app.session_title, "New session");
    assert!(app.transcript.items().is_empty());
}

#[test]
fn slash_delete_and_delete_session_open_confirmation() {
    let mut app = App::new();
    let sid = mahcode_core::SessionId::new();
    app.active_session_id = Some(sid);
    app.session_title = "Active session".into();

    type_text(&mut app, "/delete", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref q)) if q.title == "Delete session"
    ));
    assert_eq!(app.pending_delete_confirmation, Some(sid));

    app.active_modal = None;
    app.pending_delete_confirmation = None;

    type_text(&mut app, "/delete-session", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(
        app.active_modal,
        Some(TuiModal::Question(ref q)) if q.title == "Delete session"
    ));
    assert_eq!(app.pending_delete_confirmation, Some(sid));
}

#[test]
fn slash_sess_filters_to_sessions() {
    let mut app = App::new();
    type_text(&mut app, "/sess", &ws_sender());

    assert!(app.command_suggestions.active);
    assert_eq!(app.command_suggestions.matches.len(), 1);
    assert_eq!(app.command_suggestions.matches[0].command, "/sessions");
}

#[test]
fn slash_mod_filters_to_model() {
    let mut app = App::new();
    type_text(&mut app, "/mod", &ws_sender());

    assert_eq!(app.command_suggestions.matches.len(), 1);
    assert_eq!(app.command_suggestions.matches[0].command, "/model");
}

#[test]
fn slash_matching_is_case_insensitive() {
    let mut app = App::new();
    type_text(&mut app, "/MODEL", &ws_sender());

    assert_eq!(app.command_suggestions.matches.len(), 1);
    assert_eq!(app.command_suggestions.matches[0].command, "/model");
}

#[test]
fn slash_without_matches_stays_active_with_empty_list() {
    let mut app = App::new();
    type_text(&mut app, "/zq", &ws_sender());

    assert!(app.command_suggestions.active);
    assert!(app.command_suggestions.matches.is_empty());
}

#[test]
fn enter_executes_top_match_opens_model_picker() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn enter_executes_selected_match_opens_sessions() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());
    app.handle_key_event(
        KeyEvent::new(KeyCode::Down, crossterm::event::KeyModifiers::NONE),
        &ws_sender(),
    );
    app.handle_key_event(enter(), &ws_sender());

    assert!(matches!(app.active_modal, Some(TuiModal::Sessions)));
    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn enter_prefills_watchdog_suggestion_for_required_arguments() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = crate::TuiWsSender::test_new(tx);
    let session_id = mahcode_core::SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);

    type_text(&mut app, "/wat", &sender);
    assert_eq!(app.command_suggestions.matches[0].command, "/watchdog");
    app.handle_key_event(enter(), &sender);

    assert_eq!(app.input.buffer, "/watchdog ");
    assert_eq!(app.input.cursor, app.input.buffer.len());
    assert!(!app.command_suggestions.active);
    assert!(rx.try_recv().is_err());
    assert!(app.transcript.items().is_empty());

    type_text(&mut app, "on", &sender);
    assert!(!app.command_suggestions.active);
    app.handle_key_event(enter(), &sender);

    assert!(matches!(
        rx.try_recv(),
        Ok(crate::WsCommand::SetWatchdogEnabled {
            session_id: id,
            enabled: true,
        }) if id == session_id
    ));
    assert!(app.input.is_empty());
}

#[test]
fn up_down_navigate_suggestion_selection() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());
    assert_eq!(app.command_suggestions.selected, 0);

    app.handle_key_event(
        KeyEvent::new(KeyCode::Down, crossterm::event::KeyModifiers::NONE),
        &ws_sender(),
    );
    assert_eq!(app.command_suggestions.selected, 1);
    assert_eq!(app.command_suggestions.matches[1].command, "/sessions");

    app.handle_key_event(
        KeyEvent::new(KeyCode::Down, crossterm::event::KeyModifiers::NONE),
        &ws_sender(),
    );
    assert_eq!(app.command_suggestions.selected, 2);

    app.handle_key_event(up(), &ws_sender());
    assert_eq!(app.command_suggestions.selected, 1);
}

#[test]
fn tab_autocompletes_selected_command_into_buffer() {
    let mut app = App::new();
    type_text(&mut app, "/mo", &ws_sender());
    assert_eq!(app.command_suggestions.matches[0].command, "/model");

    app.handle_key_event(tab(), &ws_sender());

    assert_eq!(app.input.buffer, "/model");
    assert_eq!(app.input.cursor, 6);
    // The buffer still starts with `/`, so the popup stays open.
    assert!(app.command_suggestions.active);
    assert_eq!(app.command_suggestions.matches.len(), 1);

    // Enter then executes the autocompleted command.
    app.handle_key_event(enter(), &ws_sender());
    assert!(matches!(app.active_modal, Some(TuiModal::ModelPicker)));
    assert!(app.input.is_empty());
}

#[test]
fn tab_does_not_toggle_side_panel_while_suggestions_are_open() {
    let mut app = App::new();
    type_text(&mut app, "/z", &ws_sender());

    app.handle_key_event(tab(), &ws_sender());

    assert_eq!(app.input.buffer, "/z");
    assert_eq!(app.side_panel, crate::SidePanelMode::None);
}

#[test]
fn esc_dismisses_suggestions_and_clears_input() {
    let mut app = App::new();
    type_text(&mut app, "/sess", &ws_sender());
    assert!(app.command_suggestions.active);

    app.handle_key_event(esc(), &ws_sender());

    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn enter_without_matching_suggestion_pushes_unknown_hint() {
    let mut app = App::new();
    type_text(&mut app, "/zq", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert_eq!(app.transcript.items().len(), 1);
    assert!(
        matches!(app.transcript.items().last(), Some(crate::TranscriptItem::System(hint)) if hint == "Unknown command '/zq'. Type /help for available commands.")
    );
    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn render_shows_suggestions_popup_above_input() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());

    let area = Rect::new(0, 0, 100, 40);
    let input_y = crate::layout::layout(area, None).input.y;
    let buf = render_app(&app, area);
    let text = buf_text(&buf);

    assert!(text.contains("▶ /model"));
    assert!(text.contains("Select active LLM model"));
    assert!(text.contains("/help"));

    // The highlighted row marker sits on a row above the input box.
    let accent = app.theme.accent;
    let bold = ratatui::style::Modifier::BOLD;
    let mut found: Option<(u16, u16)> = None;
    for y in 0..area.height {
        for x in 0..area.width {
            if let Some(cell) = buf.cell((x, y)) {
                if cell.symbol() == "▶"
                    && cell.style().fg == Some(accent)
                    && cell.style().add_modifier.contains(bold)
                {
                    found = Some((x, y));
                }
            }
        }
    }
    let (_, row) = found.expect("the highlighted suggestion row is rendered");
    assert!(
        row < input_y,
        "suggestion row {row} is not above the input at {input_y}"
    );
}

#[test]
fn suggestions_state_reset_after_normal_message() {
    let mut app = App::new();
    type_text(&mut app, "/", &ws_sender());
    assert!(app.command_suggestions.active);

    type_text(&mut app, "hello", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());

    assert!(app.input.is_empty());
    assert!(!app.command_suggestions.active);
}

#[test]
fn command_suggestion_state_clone_and_default() {
    let state = CommandSuggestionState {
        active: true,
        selected: 3,
        ..Default::default()
    };

    let clone = state.clone();
    assert_eq!(clone, state);
    assert_eq!(CommandSuggestionState::default().selected, 0);
}

#[test]
fn slash_compact_sends_compact_ws_command_streams_summary_and_preserves_session_usage() {
    let mut app = App::new();
    let sid = mahcode_core::SessionId::new();
    app.active_session_id = Some(sid);
    app.transcript
        .push(crate::TranscriptItem::User("initial question".to_string()));
    app.session_token_usage.input_tokens = 12_500;
    app.session_token_usage.output_tokens = 3_200;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = crate::TuiWsSender::test_new(tx);

    type_text(&mut app, "/compact", &sender);
    app.handle_key_event(enter(), &sender);

    // 1. `/compact` sets `is_running = true` and dispatches `WsCommand::Compact`.
    assert!(app.is_running);
    let cmd = rx.try_recv().expect("Compact command sent");
    assert_eq!(
        cmd,
        crate::WsCommand::Compact {
            session_id: sid,
            model: None,
        }
    );

    // 2. Server streams start, summary, completion, and terminal events.
    let msg_id = mahcode_core::MessageId::new();
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::CompactionStarted {
            session_id: sid,
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::ThinkingDelta {
            session_id: sid,
            message_id: msg_id,
            delta: "Analyzing conversation history...".to_string(),
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::TokenDelta {
            session_id: sid,
            message_id: msg_id,
            delta: "### Objective & Current Goal\nCompacted summary.".to_string(),
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::CompactionCompleted {
            session_id: sid,
            original_message_count: 4,
            compacted_message_count: 1,
            tokens_before: 15_700,
            tokens_after: 420,
            summary: None,
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::TurnCompleted {
            session_id: sid,
            duration_ms: 850,
        }),
        &sender,
    );
    app.handle_server_message(
        crate::WsServerMessage::Event(mahcode_core::SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: mahcode_core::SessionStatus::Idle,
        }),
        &sender,
    );

    // 3. Visual history remains intact AND the streamed compaction result is appended.
    assert!(!app.is_running);
    assert_eq!(app.transcript.items().len(), 4);
    assert!(matches!(
        &app.transcript.items()[0],
        crate::TranscriptItem::User(t) if t == "initial question"
    ));
    assert!(matches!(
        &app.transcript.items()[1],
        crate::TranscriptItem::System(text) if text == "--- Compaction Started ---"
    ));
    assert!(matches!(
        &app.transcript.items()[2],
        crate::TranscriptItem::Assistant { content, thinking: Some(_), .. }
            if content.contains("Compacted summary.")
    ));
    assert!(matches!(
        &app.transcript.items()[3],
        crate::TranscriptItem::System(text) if text == "--- Compaction Completed ---"
    ));

    // 4. Compaction estimates do not replace cumulative provider-reported usage.
    assert_eq!(app.session_token_usage.input_tokens, 12_500);
    assert_eq!(app.session_token_usage.output_tokens, 3_200);
}

#[test]
fn pasted_file_paths_are_not_misinterpreted_as_slash_commands() {
    let mut app = App::new();
    let sender = ws_sender();

    // Absolute file paths must return false so they are submitted as regular user messages
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/Users/nc/shot.png",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/Users/nc/.mothership/drops/Screenshot.png here",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/tmp/file.txt",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/var/log/syslog",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/etc/hosts",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app, "/", &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "//comment",
        &sender
    ));
    assert!(!super::app_modal::handle_slash_command(
        &mut app,
        "/\\escaped",
        &sender
    ));

    // Ensure transcript does not have "Unknown command" messages
    assert!(app.transcript.items().is_empty());
}

#[test]
fn valid_and_invalid_slash_command_keywords() {
    let mut app = App::new();
    let sender = ws_sender();

    // Valid commands return true
    assert!(super::app_modal::handle_slash_command(
        &mut app, "/help", &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app, "/clear", &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app,
        "/thinking",
        &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app, "/model", &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app,
        "/sessions",
        &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app, "/delete", &sender
    ));
    assert!(super::app_modal::handle_slash_command(
        &mut app,
        "/delete-session",
        &sender
    ));

    // Unknown single-token command keyword returns true and warns the user
    assert!(super::app_modal::handle_slash_command(
        &mut app,
        "/unknown_cmd",
        &sender
    ));
    assert!(matches!(
        app.transcript.items().last(),
        Some(crate::TranscriptItem::System(msg)) if msg.contains("Unknown command '/unknown_cmd'")
    ));
}

#[test]
fn submitting_pasted_file_path_submits_user_message() {
    let mut app = App::new();
    let sender = ws_sender();
    let sid = mahcode_core::SessionId::new();
    app.active_session_id = Some(sid);

    type_text(&mut app, "/Users/nc/screenshot.png here", &sender);
    app.handle_key_event(enter(), &sender);

    // It should NOT be rejected with unknown command; it should be added to the transcript
    assert_eq!(app.transcript.items().len(), 1);
    assert!(matches!(
        &app.transcript.items()[0],
        crate::TranscriptItem::User(text) if text == "/Users/nc/screenshot.png here"
    ));
}

#[test]
fn slash_refresh_models_command_and_aliases() {
    let sender = ws_sender();

    for cmd in ["/refresh-models", "/refresh-providers"] {
        let mut app = App::new();
        type_text(&mut app, cmd, &sender);
        app.handle_key_event(enter(), &sender);

        assert!(app.pending_provider_refresh);
        assert!(matches!(
            app.transcript.items().last(),
            Some(crate::TranscriptItem::System(msg))
                if msg == "Refreshing model providers..."
        ));

        let models = vec![crate::modals::ModelSummary {
            id: "opencode-go/test-model".to_string(),
            provider: "opencode-go".to_string(),
            name: "Test Model".to_string(),
            context_window_tokens: Some(128_000),
        }];
        app.complete_provider_refresh(models);
        assert_eq!(app.available_models.len(), 1);
        assert!(matches!(
            app.transcript.items().last(),
            Some(crate::TranscriptItem::System(msg)) if msg == "Refreshed 1 models."
        ));
    }
}

#[test]
fn has_active_animation_detects_running_and_transient_states() {
    let mut app = App::new();
    assert!(!app.has_active_animation());

    app.is_running = true;
    assert!(app.has_active_animation());
    app.is_running = false;
    assert!(!app.has_active_animation());

    app.remote_only_running = true;
    assert!(app.has_active_animation());
    app.remote_only_running = false;
    assert!(!app.has_active_animation());

    app.status_hint = Some("Transient message".to_string());
    assert!(app.has_active_animation());
    app.status_hint = None;
    assert!(!app.has_active_animation());

    app.available_sessions = vec![crate::modals::SessionSummary {
        id: mahcode_core::SessionId::new(),
        project: "".to_string(),
        title: "Child".to_string(),
        status: "running".to_string(),
    }];
    assert!(app.has_active_animation());
}

#[test]
fn slash_exit_command_sets_should_quit() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = crate::TuiWsSender::test_new(tx);
    let mut app = App::new();
    assert!(!app.should_quit);

    type_text(&mut app, "/exit", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(app.should_quit);

    app.should_quit = false;
    type_text(&mut app, "/quit", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(app.should_quit);
}

#[test]
fn slash_navigation_toggles_and_sets_sidebar_visibility() {
    let sender = ws_sender();
    let mut app = App::new();
    assert!(app.sidebar_visible);

    app.sidebar_list_focused = true;
    type_text(&mut app, "/navigation", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(!app.sidebar_visible);
    assert!(!app.sidebar_list_focused);

    type_text(&mut app, "/nav on", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(app.sidebar_visible);

    type_text(&mut app, "/sidebar off", &sender);
    app.handle_key_event(enter(), &sender);
    assert!(!app.sidebar_visible);
}
