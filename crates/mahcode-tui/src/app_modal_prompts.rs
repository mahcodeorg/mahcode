//! Keyboard handlers for structured Question and Permission modals.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::PermissionDecision;

use super::{rename_session, save_provider_integration};
use crate::TranscriptItem;
use crate::app::App;
use crate::modals::{QuestionMode, TuiModal};

/// Handles the structured question modal independently of list-modal
/// navigation. Enter selects while editing and submits only from preview.
pub(super) fn handle_question_key(app: &mut App, key: KeyEvent) {
    let question = match app.active_modal.as_mut() {
        Some(TuiModal::Question(question)) => question,
        _ => return,
    };

    match key.code {
        KeyCode::Esc => {
            if app.pending_integration_provider.is_some() {
                app.pending_integration_provider = None;
                app.active_modal = Some(TuiModal::ConnectIntegration);
                app.modal_selected = 0;
                app.modal_filter.clear();
                return;
            }
            if question.mode == QuestionMode::Interactive && question.preview {
                question.preview = false;
            } else {
                app.active_modal = None;
                app.modal_selected = 0;
                app.modal_filter.clear();
                app.active_question_request = None;
            }
        }
        KeyCode::Tab if question.mode == QuestionMode::Interactive => {
            if !question.preview
                && !question.multi
                && !question.selection_touched
                && question.focused < question.options.len()
            {
                question.select_focused();
            }
            question.preview = !question.preview;
        }
        KeyCode::Up if question.mode == QuestionMode::Interactive && !question.preview => {
            question.move_focus(-1);
        }
        KeyCode::Down if question.mode == QuestionMode::Interactive && !question.preview => {
            question.move_focus(1);
        }
        KeyCode::Enter if app.pending_integration_provider.is_some() => {
            let provider = app.pending_integration_provider.take().unwrap();
            let answer = question.buffer.trim().to_string();
            app.favorite_models = crate::modals::load_favorite_models();
            app.active_modal = Some(TuiModal::ModelPicker);
            app.modal_filter.clear();
            app.modal_selected = 0;
            if !answer.is_empty() {
                save_provider_integration(app, &provider, &answer);
            }
        }
        KeyCode::Enter if question.mode == QuestionMode::Rename => {
            let answer = question.buffer.trim().to_string();
            app.active_modal = None;
            app.modal_filter.clear();
            app.modal_selected = 0;
            if !answer.is_empty() {
                rename_session(app, answer);
            }
        }
        KeyCode::Enter if question.mode == QuestionMode::TextEntry => {}
        KeyCode::Enter if question.preview => {
            if let Some(answer) = question.take_answer() {
                app.pending_question_answer = Some(answer);
                if let Some(answer) = &app.pending_question_answer {
                    app.transcript.push(TranscriptItem::User(answer.clone()));
                }
                app.active_modal = None;
                app.modal_filter.clear();
                app.modal_selected = 0;
            }
        }
        KeyCode::Enter => question.toggle_focused(),
        KeyCode::Left
            if !question.preview
                && (question.mode == QuestionMode::TextEntry
                    || question.mode == QuestionMode::Rename
                    || question.mode == QuestionMode::Interactive)
                && question.focused == question.options.len() =>
        {
            question.cursor_left();
        }
        KeyCode::Right
            if !question.preview
                && (question.mode == QuestionMode::TextEntry
                    || question.mode == QuestionMode::Rename
                    || question.mode == QuestionMode::Interactive)
                && question.focused == question.options.len() =>
        {
            question.cursor_right();
        }
        KeyCode::Backspace
            if !question.preview
                && (question.mode == QuestionMode::Rename
                    || question.focused == question.options.len()) =>
        {
            let _ = question.backspace();
        }
        KeyCode::Char(c)
            if !question.preview
                && (question.mode == QuestionMode::Rename
                    || question.focused == question.options.len())
                && !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
        {
            question.focus_custom_answer();
            question.insert_char(c);
        }
        _ => {}
    }
}

pub(super) fn handle_permission_key(app: &mut App, key: KeyEvent) {
    let action = match (app.active_modal.as_mut(), key.code) {
        (Some(TuiModal::Permission(prompt)), KeyCode::Up) => {
            prompt.move_focus(-1);
            None
        }
        (Some(TuiModal::Permission(prompt)), KeyCode::Down) => {
            prompt.move_focus(1);
            None
        }
        (Some(TuiModal::Permission(prompt)), KeyCode::Enter) => Some((
            prompt.session_id,
            prompt.request_id.clone(),
            prompt.decision(),
        )),
        (Some(TuiModal::Permission(prompt)), KeyCode::Esc) => Some((
            prompt.session_id,
            prompt.request_id.clone(),
            PermissionDecision::Deny,
        )),
        _ => None,
    };
    let Some(answer) = action else {
        return;
    };
    app.pending_permission_answer = Some(answer);
    app.active_modal = None;
    app.modal_filter.clear();
    app.modal_selected = 0;
}
