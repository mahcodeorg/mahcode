//! Modal and command-suggestion handling for [`App`].
//!
//! These free functions operate on [`crate::app::App`] from a sibling module
//! so that `app.rs` stays under the file-size cap. All fields they touch are
//! `pub`, so no accessor changes are required.

use crossterm::event::{KeyCode, KeyEvent};

use crate::{
    CommandSuggestionState, COMMAND_CATALOG, TranscriptItem, filter_commands,
};
use crate::app::App;
use crate::modals::{
    modal_row_count, modal_rows, sessions_rows, NEW_SESSION_LABEL, TuiModal,
};

/// Routes keys to the active modal: `ESC` closes it, arrow keys navigate
/// the modal's list, `Enter` confirms a selection, and any other modal
/// types their characters into the modal's filter (a question modal
/// types into its write-in buffer instead).
pub(crate) fn handle_modal_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        KeyCode::Up => {
            let len = modal_row_count(
                app.active_modal.as_ref().expect("handle_modal_key is only called with a modal open"),
                &app.modal_filter,
                &app.available_sessions,
            );
            let max = len.saturating_sub(1);
            app.modal_selected = app.modal_selected.saturating_sub(1).min(max);
        }
        KeyCode::Down => {
            let len = modal_row_count(
                app.active_modal.as_ref().expect("handle_modal_key is only called with a modal open"),
                &app.modal_filter,
                &app.available_sessions,
            );
            let max = len.saturating_sub(1);
            app.modal_selected = (app.modal_selected + 1).min(max);
        }
        KeyCode::Enter => {
            match app.active_modal {
                Some(TuiModal::ModelPicker) => {
                    let rows = modal_rows(&TuiModal::ModelPicker, &app.modal_filter, &app.available_sessions);
                    if let Some(row) = rows.get(app.modal_selected) {
                        app.active_model = Some(row.label.clone());
                        app.input.model_label = row.label.clone();
                    }
                }
                Some(TuiModal::Sessions) => {
                    let rows = modal_rows(&TuiModal::Sessions, &app.modal_filter, &app.available_sessions);
                    if let Some(row) = rows.get(app.modal_selected) {
                        if row.label == NEW_SESSION_LABEL {
                            // "+ New session": start a brand-new session. The
                            // active session id is cleared until the user sends
                            // their first message, at which point the server
                            // lazily creates the session.
                            app.active_session_id = None;
                            app.session_title = "New session".to_string();
                            app.transcript.clear();
                        } else {
                            // Existing session: the sentinel occupies row 0,
                            // so offset into the real session list by one.
                            if let Some(summary) =
                                sessions_rows(&app.available_sessions, &app.modal_filter)
                                    .get(app.modal_selected.saturating_sub(1))
                                    .cloned()
                            {
                                app.active_session_id = Some(summary.id);
                                app.session_title = summary.title.clone();
                            }
                        }
                    }
                }
                Some(TuiModal::Help) => {}
                Some(TuiModal::Question(_)) => {
                    // Submit the rename prompt: apply the write-in buffer
                    // as the new session title.
                    let answer = app
                        .active_modal
                        .as_mut()
                        .and_then(|modal| match modal {
                            TuiModal::Question(q) => Some(q.buffer.trim().to_string()),
                            _ => None,
                        });
                    app.active_modal = None;
                    app.modal_filter.clear();
                    app.modal_selected = 0;
                    if let Some(answer) = answer.filter(|a| !a.is_empty()) {
                        rename_session(app, answer);
                    }
                }
                _ => {}
            }
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        KeyCode::Backspace => {
            if let Some(TuiModal::Question(question)) = app.active_modal.as_mut() {
                let _ = question.backspace();
            } else if let Some(c) = app.modal_filter.chars().next_back() {
                let len = c.len_utf8();
                app.modal_filter.truncate(app.modal_filter.len() - len);
                app.modal_selected = 0;
            }
        }
        KeyCode::Char(c) => {
            if let Some(TuiModal::Question(question)) = app.active_modal.as_mut() {
                question.insert_char(c);
            } else {
                app.modal_filter.push(c);
                app.modal_selected = 0;
            }
        }
        _ => {}
    }
}

/// Recomputes the floating suggestions from the current input buffer.
///
/// The popup is active whenever the buffer starts with `/`. Matches are
/// recomputed on every keystroke; the selection resets to the top match
/// whenever the filtered list changes and is clamped otherwise.
pub(crate) fn refresh_suggestions(app: &mut App) {
    let was_active = app.command_suggestions.active;
    app.command_suggestions.active = app.input.buffer.starts_with('/');
    if !app.command_suggestions.active {
        app.command_suggestions.matches.clear();
        app.command_suggestions.selected = 0;
        return;
    }
    let query = &app.input.buffer[1..];
    let matches = filter_commands(COMMAND_CATALOG, query);
    let changed = matches != app.command_suggestions.matches;
    app.command_suggestions.matches = matches;
    if changed || !was_active {
        app.command_suggestions.selected = 0;
    } else {
        let last = app.command_suggestions.matches.len().saturating_sub(1);
        app.command_suggestions.selected = app.command_suggestions.selected.min(last);
    }
}

/// Executes a command chosen from the suggestions popup: opens the
/// corresponding modal or performs the local action, then clears the
/// input buffer and dismisses the popup.
pub(crate) fn execute_suggestion(app: &mut App, command: &str) {
    match command {
        "/model" | "/models" => {
            app.active_modal = Some(TuiModal::ModelPicker);
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        "/sessions" => {
            app.active_modal = Some(TuiModal::Sessions);
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        "/overseer" => {
            app.active_modal = Some(TuiModal::Overseer);
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        "/help" => {
            app.active_modal = Some(TuiModal::Help);
        }
        "/clear" => {
            app.transcript.clear();
        }
        "/compact" => {
            app.transcript.push(TranscriptItem::System(
                "Context compaction triggered.".to_string(),
            ));
        }
        _ => {}
    }
    app.input.clear();
    app.command_suggestions = CommandSuggestionState::default();
}

/// Renames the active session (or just the displayed title when no session
/// is active) and keeps the sessions-modal list in sync.
pub(crate) fn rename_session(app: &mut App, title: String) {
    app.session_title = title.clone();
    if let Some(session_id) = app.active_session_id {
        if let Some(session) = app.available_sessions.iter_mut().find(|s| s.id == session_id) {
            session.title = title;
        }
    }
}

/// Auto-detect the context token limit for a model name or identifier.
///
/// Returns `Some(limit)` if the model is recognized, or `None` if the context limit
/// cannot be determined.
pub(crate) fn detect_context_limit(model: &str) -> Option<u64> {
    let lower = model.to_ascii_lowercase();

    // 1M token models (Gemini 1.5, 2.0, 2.5, 3.x, WireLLM virtual "main")
    if lower == "main"
        || lower.contains("wirellm")
        || lower.contains("gemini-1.5")
        || lower.contains("gemini-2.0")
        || lower.contains("gemini-2.5")
        || lower.contains("gemini-3.")
        || lower.contains("gemini")
    {
        return Some(1_000_000);
    }

    // 200k token models (Claude 3.x, Claude 3.5, Claude 3.7)
    if lower.contains("claude") || lower.contains("sonnet") || lower.contains("haiku") || lower.contains("opus") {
        return Some(200_000);
    }

    // 128k token models (GPT-4o, GPT-4-turbo, o1, o3, deepseek, qwen, nemotron, etc.)
    if lower.contains("gpt-4")
        || lower.contains("o1")
        || lower.contains("o3")
        || lower.contains("deepseek")
        || lower.contains("qwen")
        || lower.contains("mistral")
        || lower.contains("nemotron")
        || lower.contains("minimax")
        || lower.contains("kimi")
    {
        return Some(128_000);
    }

    None
}
