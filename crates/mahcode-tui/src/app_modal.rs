//! Modal and command-suggestion handling for [`App`].
//!
//! These free functions operate on [`crate::app::App`] from a sibling module
//! so that `app.rs` stays under the file-size cap. All fields they touch are
//! `pub`, so no accessor changes are required.

#[path = "app_modal_resume.rs"]
mod resume;

#[path = "app_modal_subagent.rs"]
mod subagent;

pub(crate) use subagent::handle_subagent_event;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::{PermissionDecision, SystemEvent};

use super::app_skills::refresh_skill_suggestions;
use crate::app::App;
use crate::modals::{
    NEW_SESSION_LABEL, QuestionMode, QuestionState, SessionSummary, TuiModal, modal_row_count,
    modal_rows, sessions_rows,
};
use crate::{
    COMMAND_CATALOG, CommandSuggestionState, SidePanelMode, TranscriptItem, filter_commands,
};

/// Routes keys to the active modal: `ESC` closes it, arrow keys navigate
/// the modal's list, `Enter` confirms a selection, and any other modal
/// types their characters into the modal's filter (a question modal
/// types into its write-in buffer instead).
pub(crate) fn handle_modal_key(app: &mut App, key: KeyEvent) {
    if super::app_sessions_sidebar::handle_delete_confirmation(app, key) {
        return;
    }
    if matches!(app.active_modal, Some(TuiModal::Question(_))) {
        handle_question_key(app, key);
        return;
    }
    if matches!(app.active_modal, Some(TuiModal::Permission(_))) {
        handle_permission_key(app, key);
        return;
    }

    match key.code {
        KeyCode::Esc => {
            if matches!(app.active_modal, Some(TuiModal::ConnectIntegration)) {
                app.favorite_models = crate::modals::load_favorite_models();
                app.active_modal = Some(TuiModal::ModelPicker);
                app.modal_selected = 0;
                app.modal_filter.clear();
                return;
            }
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        KeyCode::Char('a') | KeyCode::Char('A')
            if key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            handle_ctrl_a(app);
            return;
        }
        KeyCode::Char('\u{1}') => {
            handle_ctrl_a(app);
            return;
        }
        KeyCode::Char('f') | KeyCode::Char('F')
            if key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            if matches!(app.active_modal, Some(TuiModal::ModelPicker)) {
                toggle_favorite_selected_model(app);
            }
            return;
        }
        KeyCode::Char('\u{6}') => {
            if matches!(app.active_modal, Some(TuiModal::ModelPicker)) {
                toggle_favorite_selected_model(app);
            }
            return;
        }
        KeyCode::Up => {
            let len = modal_row_count(
                app.active_modal
                    .as_ref()
                    .expect("handle_modal_key is only called with a modal open"),
                &app.modal_filter,
                &app.available_sessions,
                &app.available_models,
                &app.cwd,
                app.sessions_modal_show_current_project_only,
                &app.favorite_models,
            );
            let max = len.saturating_sub(1);
            app.modal_selected = app.modal_selected.saturating_sub(1).min(max);
        }
        KeyCode::Down => {
            let len = modal_row_count(
                app.active_modal
                    .as_ref()
                    .expect("handle_modal_key is only called with a modal open"),
                &app.modal_filter,
                &app.available_sessions,
                &app.available_models,
                &app.cwd,
                app.sessions_modal_show_current_project_only,
                &app.favorite_models,
            );
            let max = len.saturating_sub(1);
            app.modal_selected = (app.modal_selected + 1).min(max);
        }
        KeyCode::Enter => {
            match app.active_modal {
                Some(TuiModal::ModelPicker) => {
                    let rows = modal_rows(
                        &TuiModal::ModelPicker,
                        &app.modal_filter,
                        &app.available_sessions,
                        &app.available_models,
                        &app.cwd,
                        app.sessions_modal_show_current_project_only,
                        &app.favorite_models,
                    );
                    if let Some(row) = rows.get(app.modal_selected) {
                        app.active_model = row.id.clone();
                        app.input.model_label = row
                            .id
                            .as_deref()
                            .and_then(|id| app.available_models.iter().find(|model| model.id == id))
                            .map(|model| {
                                crate::widgets::input::format_model_label(
                                    &model.provider,
                                    &model.name,
                                )
                            })
                            .unwrap_or_else(|| row.label.clone());
                        if let Some(model_id) = row.id.as_ref() {
                            if let Some(session_id) = app.active_session_id {
                                app.pending_model_update = Some((session_id, model_id.clone()));
                            } else {
                                app.pending_new_session_model = Some(model_id.clone());
                            }
                        }
                    }
                }
                Some(TuiModal::ConnectIntegration) => {
                    let rows = modal_rows(
                        &TuiModal::ConnectIntegration,
                        &app.modal_filter,
                        &app.available_sessions,
                        &app.available_models,
                        &app.cwd,
                        app.sessions_modal_show_current_project_only,
                        &app.favorite_models,
                    );
                    if let Some(row) = rows.get(app.modal_selected) {
                        let id = row.id.clone().unwrap_or_else(|| row.label.clone());
                        handle_connect_integration_select(app, &id);
                        return;
                    }
                }
                Some(TuiModal::Sessions) => {
                    let rows = modal_rows(
                        &TuiModal::Sessions,
                        &app.modal_filter,
                        &app.available_sessions,
                        &app.available_models,
                        &app.cwd,
                        app.sessions_modal_show_current_project_only,
                        &app.favorite_models,
                    );
                    if let Some(row) = rows.get(app.modal_selected) {
                        if row.label == NEW_SESSION_LABEL {
                            start_new_session(app);
                        } else {
                            // Existing session: the sentinel occupies row 0,
                            // so offset into the real session list by one.
                            if let Some(summary) = sessions_rows(
                                &app.available_sessions,
                                &app.modal_filter,
                                &app.cwd,
                                app.sessions_modal_show_current_project_only,
                            )
                            .get(app.modal_selected.saturating_sub(1))
                            .cloned()
                            {
                                super::app_sessions_sidebar::prepare_session_switch(
                                    app,
                                    summary.id,
                                    &summary.title,
                                );
                                app.sidebar_selected_session = Some(summary.id);
                            }
                        }
                    }
                }
                Some(TuiModal::Help) => {}
                Some(TuiModal::Question(_)) => {
                    // Submit the rename prompt: apply the write-in buffer
                    // as the new session title.
                    let answer = app.active_modal.as_mut().and_then(|modal| match modal {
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
        KeyCode::Char(c) if !c.is_control() => {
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

/// Toggles whether `app.sessions_modal_show_current_project_only` is active (in Sessions modal),
/// or opens the Connect Integration modal (in ModelPicker).
fn handle_ctrl_a(app: &mut App) {
    if matches!(app.active_modal, Some(TuiModal::Sessions)) {
        app.sessions_modal_show_current_project_only =
            !app.sessions_modal_show_current_project_only;
        app.modal_selected = 0;
    } else if matches!(app.active_modal, Some(TuiModal::ModelPicker)) {
        app.active_modal = Some(TuiModal::ConnectIntegration);
        app.modal_selected = 0;
        app.modal_filter.clear();
    }
}

/// Toggles the favorite status of the currently highlighted model in the Model Picker.
pub(crate) fn toggle_favorite_selected_model(app: &mut App) {
    let rows = modal_rows(
        &TuiModal::ModelPicker,
        &app.modal_filter,
        &app.available_sessions,
        &app.available_models,
        &app.cwd,
        app.sessions_modal_show_current_project_only,
        &app.favorite_models,
    );
    if let Some(row) = rows.get(app.modal_selected) {
        if let Some(model_id) = row.id.clone() {
            if let Some(pos) = app.favorite_models.iter().position(|id| id == &model_id) {
                app.favorite_models.remove(pos);
                app.status_hint = Some(format!("Removed {} from favorites", model_id));
            } else {
                app.favorite_models.push(model_id.clone());
                app.status_hint = Some(format!("★ Added {} to favorites", model_id));
            }
            crate::modals::save_favorite_models(&app.favorite_models);
        }
    }
}

/// Dispatches selection in the Connect Integration modal.
fn handle_connect_integration_select(app: &mut App, id: &str) {
    match id {
        "wirellm" => {
            if crate::integration_config::probe_local_wirellm() {
                let _ = crate::integration_config::configure_wirellm_in_config(
                    "http://127.0.0.1:8765/v1",
                );
                app.status_hint =
                    Some("Connected WireLLM at http://127.0.0.1:8765/v1".to_string());
                app.pending_provider_refresh = true;
                app.favorite_models = crate::modals::load_favorite_models();
                app.active_modal = Some(TuiModal::ModelPicker);
                app.modal_selected = 0;
                app.modal_filter.clear();
            } else {
                let mut state = QuestionState::single(
                    "Enter WireLLM Base URL",
                    "Base URL of the WireLLM gateway",
                    Vec::new(),
                );
                state.buffer = "http://127.0.0.1:8765/v1".to_string();
                app.pending_integration_provider = Some("wirellm".to_string());
                app.active_modal = Some(TuiModal::Question(state));
            }
        }
        "opencode-go" => {
            let _ = crate::integration_config::append_provider_to_config(
                "opencode-go",
                "https://opencode.ai/zen/go/v1",
                None,
            );
            app.status_hint = Some("Connected OpenCode Go".to_string());
            app.pending_provider_refresh = true;
            app.favorite_models = crate::modals::load_favorite_models();
            app.active_modal = Some(TuiModal::ModelPicker);
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        "custom" => {
            let mut state = QuestionState::single(
                "Enter Custom OpenAI Base URL",
                "OpenAI-compatible /v1 endpoint URL",
                Vec::new(),
            );
            state.buffer = "http://localhost:8000/v1".to_string();
            app.pending_integration_provider = Some("custom".to_string());
            app.active_modal = Some(TuiModal::Question(state));
        }
        provider @ ("anthropic" | "openai" | "gemini" | "groq" | "openrouter") => {
            app.pending_integration_provider = Some(provider.to_string());
            let title = match provider {
                "anthropic" => "Enter Anthropic API Key (sk-ant-...)",
                "openai" => "Enter OpenAI API Key (sk-...)",
                "gemini" => "Enter Google Gemini API Key (AIza...)",
                "groq" => "Enter Groq API Key (gsk_...)",
                "openrouter" => "Enter OpenRouter API Key (sk-or-...)",
                _ => "Enter API Key",
            };
            app.active_modal = Some(TuiModal::Question(QuestionState::single(
                title,
                "API key (kept private in ~/.config/mahcode/config.toml)",
                Vec::new(),
            )));
        }
        _ => {}
    }
}

/// Saves a configured integration and requests an immediate provider refresh.
fn save_provider_integration(app: &mut App, provider: &str, value: &str) {
    match provider {
        "wirellm" => {
            let _ = crate::integration_config::configure_wirellm_in_config(value);
            app.status_hint = Some(format!("Connected WireLLM at {value}"));
        }
        "custom" => {
            let _ = crate::integration_config::append_provider_to_config("custom", value, None);
            app.status_hint = Some(format!("Connected Custom provider at {value}"));
        }
        "opencode-go" => {
            let _ = crate::integration_config::append_provider_to_config(
                "opencode-go",
                "https://opencode.ai/zen/go/v1",
                Some(value),
            );
            app.status_hint = Some("Connected OpenCode Go".to_string());
        }
        _ => {
            let base_url = match provider {
                "anthropic" => "https://api.anthropic.com/v1",
                "openai" => "https://api.openai.com/v1",
                "gemini" => "https://generativelanguage.googleapis.com/v1beta/openai",
                "groq" => "https://api.groq.com/openai/v1",
                "openrouter" => "https://openrouter.ai/api/v1",
                _ => "https://api.openai.com/v1",
            };
            let _ = crate::integration_config::append_provider_to_config(
                provider,
                base_url,
                Some(value),
            );
            app.status_hint = Some(format!("Connected {provider}"));
        }
    }
    app.pending_provider_refresh = true;
}

/// Handles the structured question modal independently of list-modal
/// navigation. Enter selects while editing and submits only from preview.
fn handle_question_key(app: &mut App, key: KeyEvent) {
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
                && question.mode == QuestionMode::Interactive
                && question.focused == question.options.len() =>
        {
            question.cursor_left();
        }
        KeyCode::Right
            if !question.preview
                && question.mode == QuestionMode::Interactive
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
            question.focused = question.options.len();
            question.insert_char(c);
        }
        _ => {}
    }
}

fn handle_permission_key(app: &mut App, key: KeyEvent) {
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
        app.skill_suggestions = Default::default();
        refresh_skill_suggestions(app);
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
    refresh_skill_suggestions(app);
}

/// Executes a command chosen from the suggestions popup: opens the
/// corresponding modal or performs the local/remote action, then clears the
/// input buffer and dismisses the popup.
pub(crate) fn execute_suggestion(app: &mut App, command: &str, ws_sender: &crate::TuiWsSender) {
    let _ = handle_slash_command(app, command, ws_sender);
    app.input.clear();
    app.command_suggestions = CommandSuggestionState::default();
}

/// Dispatches a slash command string (e.g. `"/model"`, `"/compact"`,
/// `"/rename My Title"`).
///
/// A slash command identifier must be a valid single command keyword
/// (no slashes `/`, ASCII alphanumeric/underscore/hyphen, e.g. `/help`,
/// `/model`, `/compact`, `/rename`, `/sessions`, `/new`, `/clear`).
/// If the first token contains `/` or `\` or is a file path (e.g. `/Users/...`,
/// `/tmp/...`), it is NOT a slash command and returns `false` so it is submitted
/// as a regular user message.
pub(crate) fn handle_slash_command(
    app: &mut App,
    content: &str,
    ws_sender: &crate::TuiWsSender,
) -> bool {
    let trimmed = content.trim_start();
    let Some(first_word) = trimmed.split_whitespace().next() else {
        return false;
    };
    let Some(cmd) = first_word.strip_prefix('/') else {
        return false;
    };
    if cmd.is_empty()
        || !cmd
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return false;
    }

    match cmd {
        "model" | "models" => {
            app.favorite_models = crate::modals::load_favorite_models();
            app.active_modal = Some(TuiModal::ModelPicker);
            app.modal_selected = 0;
            app.modal_filter.clear();
            true
        }
        "sessions" => {
            app.active_modal = Some(TuiModal::Sessions);
            app.modal_selected = 0;
            app.modal_filter.clear();
            true
        }
        "new" => {
            start_new_session(app);
            true
        }
        "help" => {
            app.active_modal = Some(TuiModal::Help);
            true
        }
        "clear" => {
            app.transcript.clear();
            true
        }
        "exit" | "quit" => {
            app.should_quit = true;
            true
        }
        "refresh-cli-providers" | "refresh-models" | "refresh-providers" => {
            refresh_cli_providers(app);
            true
        }
        "compact" => {
            trigger_compaction(app, ws_sender);
            true
        }
        "watchdog" => {
            let option = trimmed.strip_prefix("/watchdog").unwrap_or("").trim();
            let enabled = match option {
                "on" => true,
                "off" => false,
                _ => {
                    app.transcript.push(TranscriptItem::System(
                        "Usage: /watchdog on|off".to_string(),
                    ));
                    return true;
                }
            };
            let Some(session_id) = app.active_session_id else {
                app.transcript.push(TranscriptItem::System(
                    "Select or create a session before changing watchdog settings.".to_string(),
                ));
                return true;
            };
            ws_sender.send(crate::WsCommand::SetWatchdogEnabled {
                session_id,
                enabled,
            });
            app.transcript.push(TranscriptItem::System(format!(
                "Watchdog {} requested.",
                if enabled { "enable" } else { "disable" },
            )));
            true
        }
        "thinking" | "thoughts" => {
            toggle_thinking_expanded(app);
            true
        }
        "rename" => {
            let title = trimmed
                .strip_prefix("/rename")
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                open_rename_modal(app);
            } else {
                rename_session(app, title);
            }
            true
        }
        "delete" | "delete-session" => {
            if let Some(id) = app
                .active_session_id
                .or_else(|| super::app_sessions_sidebar::selected_session(app))
            {
                super::app_sessions_sidebar::request_delete(app, id);
            }
            true
        }
        _ => {
            app.transcript.push(TranscriptItem::System(format!(
                "Unknown command '{content}'. Type /help for available commands."
            )));
            true
        }
    }
}

/// Shows a system notice in the transcript and requests an asynchronous refresh
/// of discovered CLI providers and the model cache.
pub(crate) fn refresh_cli_providers(app: &mut App) {
    app.transcript.push(TranscriptItem::System(
        "Refreshing CLI providers (Antigravity & OpenCode)...".to_string(),
    ));
    app.pending_provider_refresh = true;
}

/// Triggers an OpenCode-style context compaction turn on the daemon for the
/// active session: sets the session running so the thinking indicator and
/// streamed summary appear in the transcript.
pub(crate) fn trigger_compaction(app: &mut App, ws_sender: &crate::TuiWsSender) {
    if app.is_running {
        return;
    }
    let session_id = match app.active_session_id {
        Some(id) => id,
        None => {
            let id = mahcode_core::SessionId::new();
            app.active_session_id = Some(id);
            id
        }
    };
    app.transcript.scroll_to_bottom();
    ws_sender.send(crate::WsCommand::Compact {
        session_id,
        model: app.active_model.clone(),
    });
    app.mark_local_parent_turn();
    app.is_running = true;
}

/// Toggles the expanded/collapsed state of all thinking blocks in the transcript
/// (and any in-progress assistant turn).
pub(crate) fn toggle_thinking_expanded(app: &mut App) {
    let mut target_expanded = None;
    for item in &mut app.transcript.items {
        if let TranscriptItem::Assistant {
            thinking: Some(thinking),
            ..
        } = item
        {
            let next = *target_expanded.get_or_insert(!thinking.transcript_expanded);
            thinking.transcript_expanded = next;
            thinking.is_expanded = next;
        }
    }
    if let Some(pending) = &mut app.pending_assistant {
        if let Some(thinking) = &mut pending.thinking {
            let next = *target_expanded.get_or_insert(!thinking.transcript_expanded);
            thinking.transcript_expanded = next;
            thinking.is_expanded = next;
        }
    }
}

/// Toggles the expanded/collapsed state of all tool cards in the transcript
/// (and any in-progress assistant turn).
pub(crate) fn toggle_tools_expanded(app: &mut App) {
    let mut target_expanded = None;
    for item in &mut app.transcript.items {
        if let TranscriptItem::Assistant { tools, .. } = item {
            for tool in tools {
                let next = *target_expanded.get_or_insert(!tool.is_expanded);
                tool.is_expanded = next;
            }
        }
    }
    if let Some(pending) = &mut app.pending_assistant {
        for tool in &mut pending.tools {
            let next = *target_expanded.get_or_insert(!tool.card.is_expanded);
            tool.card.is_expanded = next;
        }
    }
}

/// Handles cursor navigation, word/line deletion, and transcript expansion
/// hotkeys (`Ctrl+T` for thinking, `Ctrl+O` for tool outputs). Returns `true`
/// when the key event was consumed.
pub(crate) fn handle_input_navigation_key(app: &mut App, key: KeyEvent) -> bool {
    let view_only = matches!(app.side_panel, SidePanelMode::Subagent(_));
    match key.code {
        KeyCode::Char('t') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            toggle_thinking_expanded(app);
            true
        }
        KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            toggle_tools_expanded(app);
            true
        }
        KeyCode::Left => {
            if !view_only {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    app.input.cursor_word_left();
                } else if key
                    .modifiers
                    .intersects(KeyModifiers::SUPER | KeyModifiers::CONTROL)
                {
                    app.input.cursor_home();
                } else {
                    app.input.cursor_left();
                }
            }
            true
        }
        KeyCode::Right => {
            if !view_only {
                if key.modifiers.contains(KeyModifiers::ALT) {
                    app.input.cursor_word_right();
                } else if key
                    .modifiers
                    .intersects(KeyModifiers::SUPER | KeyModifiers::CONTROL)
                {
                    app.input.cursor_end();
                } else {
                    app.input.cursor_right();
                }
            }
            true
        }
        KeyCode::Home => {
            if !view_only {
                app.input.cursor_home();
            }
            true
        }
        KeyCode::End => {
            if !view_only {
                app.input.cursor_end();
            }
            true
        }
        KeyCode::Delete => {
            if !view_only {
                app.input.delete();
            }
            true
        }
        KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if !view_only {
                app.input.cursor_home();
            }
            true
        }
        KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if !view_only {
                app.input.cursor_end();
            }
            true
        }
        KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if !view_only {
                app.input.delete_word_left();
            }
            true
        }
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if !view_only {
                app.input.delete_to_beginning();
            }
            true
        }
        KeyCode::Char('b') if key.modifiers.contains(KeyModifiers::ALT) => {
            if !view_only {
                app.input.cursor_word_left();
            }
            true
        }
        KeyCode::Char('f') if key.modifiers.contains(KeyModifiers::ALT) => {
            if !view_only {
                app.input.cursor_word_right();
            }
            true
        }
        _ => false,
    }
}

/// Keeps `app.available_sessions` synchronized when sessions are created or
/// renamed on the server.
pub(crate) fn record_session_meta_event(app: &mut App, event: &SystemEvent) {
    match event {
        SystemEvent::SessionCreated { session_id } => {
            if !app.available_sessions.iter().any(|s| s.id == *session_id) {
                app.available_sessions.insert(
                    0,
                    SessionSummary {
                        id: *session_id,
                        title: "New session".to_string(),
                        project: String::new(),
                        status: "idle".to_string(),
                    },
                );
            }
        }
        SystemEvent::SessionRenamed { session_id, title } => {
            if let Some(session) = app
                .available_sessions
                .iter_mut()
                .find(|s| s.id == *session_id)
            {
                session.title = title.clone();
            } else {
                app.available_sessions.insert(
                    0,
                    SessionSummary {
                        id: *session_id,
                        title: title.clone(),
                        project: String::new(),
                        status: "idle".to_string(),
                    },
                );
            }
        }
        _ => {}
    }
}

/// Records a newly spawned child subagent and initializes its view-only
/// transcript with the delegated task prompt when available.
pub(crate) fn record_subagent_spawned(
    app: &mut App,
    child_session_id: mahcode_core::SessionId,
    agent: String,
    model_id: Option<String>,
    call_id: Option<&str>,
) {
    if let Some(existing) = app
        .subagents
        .iter_mut()
        .find(|entry| entry.session_id == child_session_id)
    {
        existing.agent.clone_from(&agent);
        existing.status = "running".to_string();
    } else {
        app.subagents.push(super::SubagentInfo {
            session_id: child_session_id,
            agent: agent.clone(),
            status: "running".to_string(),
        });
    }
    let mut prompt_text = None;
    let mut card_linked = false;
    if let Some(pending) = &mut app.pending_assistant {
        if let Some(call_id) = call_id {
            if let Some(tool) = pending
                .tools
                .iter_mut()
                .find(|tool| tool.call_id == call_id)
            {
                tool.card.subagent_session_id = Some(child_session_id);
                prompt_text = tool.card.subagent_prompt().map(str::to_string);
                card_linked = true;
            }
        }
    }
    if card_linked {
        // The pending assistant is mirrored into the transcript for rendering
        // and mouse hit testing. Refresh it so clicks carry this child ID.
        app.refresh_pending();
    }
    if let Some(model_id) = model_id.as_ref() {
        let mut pending_model_updated = false;
        if let Some(pending) = &mut app.pending_assistant {
            if let Some(tool) = pending
                .tools
                .iter_mut()
                .find(|tool| tool.card.subagent_session_id == Some(child_session_id))
            {
                tool.card.subagent_model_id = Some(model_id.clone());
                pending_model_updated = true;
            }
        }
        if pending_model_updated {
            app.refresh_pending();
        }
        for (index, item) in app.transcript.items().iter().enumerate() {
            let TranscriptItem::Assistant { tools, .. } = item else {
                continue;
            };
            if !tools
                .iter()
                .any(|tool| tool.subagent_session_id == Some(child_session_id))
            {
                continue;
            }
            let mut item = item.clone();
            if let TranscriptItem::Assistant { tools, .. } = &mut item {
                for tool in tools {
                    if tool.subagent_session_id == Some(child_session_id) {
                        tool.subagent_model_id = Some(model_id.clone());
                    }
                }
            }
            app.transcript.replace_at(index, item);
            break;
        }
    }
    resume::reset_resumed_subagent_card(app, child_session_id);
    resume::mark_subagent_running(app, child_session_id, model_id, prompt_text);
}

pub(crate) fn record_subagent_completed(
    app: &mut App,
    child_session_id: mahcode_core::SessionId,
    success: bool,
) {
    if let Some(agent) = app
        .subagents
        .iter_mut()
        .find(|agent| agent.session_id == child_session_id)
    {
        agent.status = if success {
            "completed".to_string()
        } else {
            "failed".to_string()
        };
    }
    if let Some(view) = app.subagent_views.get_mut(&child_session_id) {
        view.mark_status_updated_now();
        view.finalize_stream();
    }
    subagent::finish_subagent_card(app, child_session_id, success);
}

/// Resets the TUI state for a brand-new session (`+ New session` or `/new`).
/// The active session id is cleared until the user sends their first message,
/// at which point the server lazily creates the session.
pub(crate) fn start_new_session(app: &mut App) {
    app.active_session_id = None;
    let selected_model = app
        .active_model
        .clone()
        .or_else(|| app.pending_new_session_model.clone())
        .or_else(|| {
            app.favorite_models
                .first()
                .cloned()
                .filter(|id| app.available_models.iter().any(|m| &m.id == id))
        })
        .or_else(|| app.configured_default_model.clone());
    app.active_model = selected_model.clone();
    app.pending_new_session_model = selected_model;
    app.input.model_label = app
        .active_model
        .as_deref()
        .and_then(|id| app.available_models.iter().find(|model| model.id == id))
        .map(|model| crate::widgets::input::format_model_label(&model.provider, &model.name))
        .unwrap_or_default();
    app.pending_session_switch = None;
    app.session_history_loading = false;
    app.pending_session_create = true;
    app.session_title = "New session".to_string();
    app.session_token_usage = mahcode_core::TokenUsage::default();
    app.current_prompt_input_tokens = None;
    app.subagents.clear();
    app.subagent_views.clear();
    app.pending_assistant = None;
    app.is_running = false;
    app.transcript.clear();
}

/// Opens the interactive session rename modal prefilled with the current title.
pub(crate) fn open_rename_modal(app: &mut App) {
    let question = crate::modals::QuestionState::rename(
        "Rename session",
        "New title:",
        app.session_title.clone(),
    );
    app.active_modal = Some(TuiModal::Question(question));
}
/// Renames the active session (or just the displayed title when no session
/// is active), keeps the sessions-modal list in sync, and queues the rename
/// for persistence to the daemon store.
pub(crate) fn rename_session(app: &mut App, title: String) {
    app.session_title = title.clone();
    if let Some(session_id) = app.active_session_id {
        if let Some(session) = app
            .available_sessions
            .iter_mut()
            .find(|s| s.id == session_id)
        {
            session.title = title.clone();
        } else {
            app.available_sessions.insert(
                0,
                SessionSummary {
                    id: session_id,
                    title: title.clone(),
                    project: String::new(),
                    status: "idle".to_string(),
                },
            );
        }
        app.pending_session_rename = Some((session_id, title));
    }
}
