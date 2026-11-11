//! Tests for modal interaction on [`App`]: opening modals, navigating their
//! lists, live filtering, and selecting a model or session.
//!
//! Shared helpers live in `app_tests.rs`.

use super::app_modal::start_new_session;
use super::app_tests::{down, enter, esc, type_text, up};
use super::{App, TuiModal};
use crate::TuiWsSender;
use crate::modals::{ModelSummary, SessionSummary, modal_row_count};
use mahcode_core::SessionId;

/// A few realistic sessions used by the sessions-modal tests.
fn test_sessions() -> Vec<SessionSummary> {
    vec![
        SessionSummary {
            id: SessionId::new(),
            title: "mahcode".to_string(),
            project: "~/work/mahcode".to_string(),
            status: "active".to_string(),
        },
        SessionSummary {
            id: SessionId::new(),
            title: "web app".to_string(),
            project: "~/work/web".to_string(),
            status: "idle".to_string(),
        },
    ]
}

fn test_models() -> Vec<ModelSummary> {
    vec![
        ModelSummary {
            id: "wirellm/main".to_string(),
            provider: "wirellm".to_string(),
            name: "Main".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "anthropic/claude-3-7-sonnet".to_string(),
            provider: "anthropic".to_string(),
            name: "Claude 3.7 Sonnet".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "anthropic/claude-3-5-sonnet".to_string(),
            provider: "anthropic".to_string(),
            name: "Claude 3.5 Sonnet".to_string(),
            context_window_tokens: None,
        },
        ModelSummary {
            id: "openai/gpt-4o".to_string(),
            provider: "openai".to_string(),
            name: "GPT-4o".to_string(),
            context_window_tokens: None,
        },
    ]
}

#[test]
fn modal_navigates_and_selects_model() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_models = test_models();
    app.active_session_id = Some(SessionId::new());
    app.active_modal = Some(TuiModal::ModelPicker);

    // Up from the top stays at the top.
    app.handle_key_event(up(), &sender);
    assert_eq!(app.modal_selected, 0);

    app.handle_key_event(down(), &sender);
    app.handle_key_event(down(), &sender);
    app.handle_key_event(down(), &sender);
    assert_eq!(app.modal_selected, 3);

    app.handle_key_event(up(), &sender);
    assert_eq!(app.modal_selected, 2);

    // Enter selects the highlighted model and closes the modal.
    app.handle_key_event(enter(), &sender);
    assert_eq!(
        app.active_model,
        Some("anthropic/claude-3-5-sonnet".to_string())
    );
    assert_eq!(app.input.model_label, "Anthropic / Claude 3.5 Sonnet");
    assert_eq!(
        app.pending_model_update,
        Some((
            app.active_session_id.unwrap(),
            "anthropic/claude-3-5-sonnet".to_string()
        ))
    );
    assert_eq!(app.active_modal, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
}

#[test]
fn new_session_model_is_queued_for_persistence_after_first_send() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_models = test_models();
    app.active_modal = Some(TuiModal::ModelPicker);

    app.handle_key_event(enter(), &sender);
    assert_eq!(
        app.pending_new_session_model.as_deref(),
        Some("wirellm/main")
    );

    type_text(&mut app, "hello", &sender);
    app.handle_key_event(enter(), &sender);
    let session_id = app.active_session_id.expect("first send allocates session");
    assert_eq!(
        app.pending_model_update,
        Some((session_id, "wirellm/main".to_string()))
    );
    assert_eq!(app.pending_new_session_model, None);
}

#[test]
fn starting_another_new_session_preserves_the_previous_draft_model() {
    let mut app = App::new();
    app.pending_new_session_model = Some("provider/old-draft-choice".to_string());
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        settings_valid: true,
        ..Default::default()
    });

    start_new_session(&mut app);

    assert_eq!(
        app.pending_new_session_model.as_deref(),
        Some("provider/old-draft-choice")
    );
    assert_eq!(
        app.active_model.as_deref(),
        Some("provider/old-draft-choice")
    );
    assert!(app.compaction_settings.is_none());
}

#[test]
fn modal_down_is_capped_at_items_length() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_models = test_models();
    app.active_modal = Some(TuiModal::ModelPicker);

    let total = modal_row_count(&TuiModal::ModelPicker, "", &[], &app.available_models, "", false, &[]);

    // Well past the bottom: selected stops at the last valid row index,
    // never at `total` (out of range).
    for _ in 0..100 {
        app.handle_key_event(down(), &sender);
    }
    assert_eq!(app.modal_selected, total.saturating_sub(1));

    // Walking back into range still works (saturating at zero).
    for _ in 0..10 {
        app.handle_key_event(up(), &sender);
    }
    assert_eq!(app.modal_selected, 0);

    // Down once and Enter selects the second row.
    app.handle_key_event(down(), &sender);
    app.handle_key_event(enter(), &sender);
    assert_eq!(
        app.active_model,
        Some("anthropic/claude-3-7-sonnet".to_string())
    );
    assert_eq!(app.active_modal, None);

    // Reopen with an out-of-range selection: Enter selects nothing.
    app.active_modal = Some(TuiModal::ModelPicker);
    app.modal_selected = total;
    app.handle_key_event(enter(), &sender);
    assert_eq!(
        app.active_model,
        Some("anthropic/claude-3-7-sonnet".to_string())
    );
    assert_eq!(app.active_modal, None);
}

#[test]
fn modal_filter_applies_before_selecting_model() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_models = test_models();
    app.active_modal = Some(TuiModal::ModelPicker);

    // Typing into the filter resets the selection and filters rows live.
    type_text(&mut app, "claude", &sender);
    assert_eq!(app.modal_filter, "claude");
    assert_eq!(app.modal_selected, 0);

    // Two claude models: 0 = Claude 3.7 Sonnet, 1 = Claude 3.5 Sonnet.
    app.handle_key_event(down(), &sender);
    assert_eq!(app.modal_selected, 1);

    app.handle_key_event(enter(), &sender);
    assert_eq!(
        app.active_model,
        Some("anthropic/claude-3-5-sonnet".to_string())
    );
    assert_eq!(app.input.model_label, "Anthropic / Claude 3.5 Sonnet");
    assert_eq!(app.active_modal, None);
    assert!(app.modal_filter.is_empty());
}

#[test]
fn modal_navigates_and_closes_sessions() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_sessions = test_sessions();
    app.active_modal = Some(TuiModal::Sessions);

    // Row 0 is "+ New session", row 1 is "mahcode", row 2 is "web app".
    app.handle_key_event(down(), &sender);
    app.handle_key_event(down(), &sender);
    assert_eq!(app.modal_selected, 2);

    // Enter on "web app" switches to it: active session id and title follow
    // the selection, so the CLI can re-subscribe and load its history.
    let selected_id = app.available_sessions[1].id;
    let selected_title = app.available_sessions[1].title.clone();
    app.handle_key_event(enter(), &sender);
    assert_eq!(app.active_modal, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
    assert_eq!(app.active_session_id, Some(selected_id));
    assert_eq!(app.session_title, selected_title);
}

#[test]
fn modal_new_session_clears_active_session() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.available_sessions = test_sessions();
    app.active_session_id = Some(test_sessions()[0].id);
    app.session_title = "Old Title".to_string();
    app.active_modal = Some(TuiModal::Sessions);

    // Row 0 is "+ New session": selecting it clears the active session.
    app.handle_key_event(enter(), &sender);
    assert_eq!(app.active_modal, None);
    assert_eq!(app.modal_selected, 0);
    assert!(app.modal_filter.is_empty());
    assert_eq!(app.active_session_id, None);
    assert_eq!(app.session_title, "New session");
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
fn model_picker_ctrl_a_opens_connect_integration_modal() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);
    app.available_models = test_models();

    // Ctrl+A opens ConnectIntegration modal
    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('a'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &sender,
    );
    assert_eq!(app.active_modal, Some(TuiModal::ConnectIntegration));

    // Esc inside ConnectIntegration returns to ModelPicker
    app.handle_key_event(esc(), &sender);
    assert_eq!(app.active_modal, Some(TuiModal::ModelPicker));
}

#[test]
fn model_picker_ctrl_f_toggles_favorite_on_selected_model() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let sender = TuiWsSender::test_new(tx);
    let mut app = App::new();
    app.active_modal = Some(TuiModal::ModelPicker);
    app.available_models = test_models();
    assert!(app.favorite_models.is_empty());

    // Row 0 is "wirellm/main"
    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('f'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &sender,
    );
    assert_eq!(app.favorite_models, vec!["wirellm/main".to_string()]);
    assert!(app.status_hint.as_deref().unwrap().contains("Added"));

    // Toggling again removes it
    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('f'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &sender,
    );
    assert!(app.favorite_models.is_empty());
    assert!(app.status_hint.as_deref().unwrap().contains("Removed"));
}
