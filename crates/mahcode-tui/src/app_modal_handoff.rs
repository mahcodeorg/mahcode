//! Keyboard handling and initialization for the `/handoff` TUI modal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::TranscriptItem;
use crate::app::App;
use crate::handoff_modal::{
    HandoffModalState, handoff_rows, is_external_cli_model_id, load_cached_handoff_model,
    native_handoff_models, save_cached_handoff_model,
};
use crate::modals::TuiModal;

/// Opens the `/handoff` modal, pre-selecting the cached handoff model (or the
/// active model if native, or the first available native model).
pub(crate) fn open_handoff_modal(app: &mut App) {
    if app.active_session_id.is_none() {
        app.transcript.push(TranscriptItem::System(
            "Start or select a session before running /handoff.".to_string(),
        ));
        return;
    }

    let native = native_handoff_models(&app.available_models);
    let preselected = load_cached_handoff_model()
        .filter(|id| native.is_empty() || native.iter().any(|m| &m.id == id))
        .or_else(|| {
            app.active_model
                .clone()
                .filter(|id| !is_external_cli_model_id(id))
                .filter(|id| native.is_empty() || native.iter().any(|m| &m.id == id))
        })
        .or_else(|| native.first().map(|m| m.id.clone()));

    app.favorite_models = crate::modals::load_favorite_models();
    app.modal_filter.clear();
    let rows = handoff_rows(
        &app.available_models,
        &app.favorite_models,
        preselected.as_deref(),
        "",
    );
    app.modal_selected = preselected
        .as_deref()
        .and_then(|sel| rows.iter().position(|r| r.id.as_deref() == Some(sel)))
        .unwrap_or(0);

    app.active_modal = Some(TuiModal::Handoff(HandoffModalState {
        selected_model: preselected,
        confirm_focused: true,
        in_progress: false,
        stage: String::new(),
        streamed_text: String::new(),
        awaiting_section: true,
        ..Default::default()
    }));
    app.pending_handoff_lookup = app.active_session_id;
}

/// Handles key events while [`TuiModal::Handoff`] is open.
pub(crate) fn handle_handoff_key(app: &mut App, key: KeyEvent) {
    let Some(TuiModal::Handoff(mut state)) = app.active_modal.clone() else {
        return;
    };

    if state.in_progress {
        if key.code == KeyCode::Esc {
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        return;
    }

    match key.code {
        KeyCode::Esc => {
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right => {
            state.confirm_focused = !state.confirm_focused;
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        KeyCode::Char(' ') => {
            state.override_current = !state.override_current;
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        KeyCode::Up => {
            state.picked = true;
            let rows = handoff_rows(
                &app.available_models,
                &app.favorite_models,
                state.selected_model.as_deref(),
                &app.modal_filter,
            );
            let max = rows.len().saturating_sub(1);
            app.modal_selected = app.modal_selected.saturating_sub(1).min(max);
            if let Some(id) = rows.get(app.modal_selected).and_then(|r| r.id.clone()) {
                state.selected_model = Some(id);
            }
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        KeyCode::Down => {
            state.picked = true;
            let rows = handoff_rows(
                &app.available_models,
                &app.favorite_models,
                state.selected_model.as_deref(),
                &app.modal_filter,
            );
            let max = rows.len().saturating_sub(1);
            app.modal_selected = (app.modal_selected + 1).min(max);
            if let Some(id) = rows.get(app.modal_selected).and_then(|r| r.id.clone()) {
                state.selected_model = Some(id);
            }
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        KeyCode::Enter => {
            if !state.confirm_focused {
                app.active_modal = None;
                app.modal_selected = 0;
                app.modal_filter.clear();
                return;
            }
            if state.awaiting_section {
                app.status_hint = Some("Checking which model this chat uses...".to_string());
                app.status_hint_ttl = 60;
                return;
            }
            let Some(model_id) = state.selected_model.clone() else {
                app.status_hint = Some(if state.private {
                    "Pick a model: no Private utility model is set".to_string()
                } else {
                    "No native model available for handoff".to_string()
                });
                app.status_hint_ttl = 60;
                return;
            };
            let Some(session_id) = app.active_session_id else {
                app.active_modal = None;
                return;
            };
            if !state.private {
                save_cached_handoff_model(&model_id);
            }
            state.in_progress = true;
            state.stage = format!("Summarizing with {model_id}...");
            state.streamed_text.clear();
            app.pending_handoff = Some((session_id, model_id, state.override_current));
            app.active_modal = Some(TuiModal::Handoff(state.clone()));
            app.modal_selected = 0;
            app.modal_filter.clear();
            app.status_hint = Some(if state.override_current {
                "Replacing current session...".to_string()
            } else {
                "Creating handoff session...".to_string()
            });
            app.status_hint_ttl = 120;
        }
        KeyCode::Backspace => {
            app.modal_filter.pop();
            state.picked = true;
            sync_filtered_selection(app, &mut state);
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.modal_filter.push(c);
            state.picked = true;
            sync_filtered_selection(app, &mut state);
            app.active_modal = Some(TuiModal::Handoff(state));
        }
        _ => {}
    }
}

fn sync_filtered_selection(app: &mut App, state: &mut HandoffModalState) {
    let rows = handoff_rows(
        &app.available_models,
        &app.favorite_models,
        state.selected_model.as_deref(),
        &app.modal_filter,
    );
    app.modal_selected = 0;
    if let Some(id) = rows.first().and_then(|r| r.id.clone()) {
        state.selected_model = Some(id);
    }
}
