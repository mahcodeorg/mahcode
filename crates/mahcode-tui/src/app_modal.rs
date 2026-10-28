//! Modal and command-suggestion handling for [`App`].
//!
//! These free functions operate on [`crate::app::App`] from a sibling module
//! so that `app.rs` stays under the file-size cap. All fields they touch are
//! `pub`, so no accessor changes are required.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use mahcode_core::SystemEvent;

use super::app_skills::refresh_skill_suggestions;
use crate::app::App;
use crate::modals::{
    NEW_SESSION_LABEL, QuestionMode, SessionSummary, TuiModal, modal_row_count, modal_rows,
    sessions_rows,
};
use crate::{
    COMMAND_CATALOG, CommandSuggestionState, SidePanelMode, TranscriptItem, TranscriptWidget,
    filter_commands,
};

/// Routes keys to the active modal: `ESC` closes it, arrow keys navigate
/// the modal's list, `Enter` confirms a selection, and any other modal
/// types their characters into the modal's filter (a question modal
/// types into its write-in buffer instead).
pub(crate) fn handle_modal_key(app: &mut App, key: KeyEvent) {
    if matches!(app.active_modal, Some(TuiModal::Question(_))) {
        handle_question_key(app, key);
        return;
    }

    match key.code {
        KeyCode::Esc => {
            app.active_modal = None;
            app.modal_selected = 0;
            app.modal_filter.clear();
        }
        KeyCode::Up => {
            let len = modal_row_count(
                app.active_modal
                    .as_ref()
                    .expect("handle_modal_key is only called with a modal open"),
                &app.modal_filter,
                &app.available_sessions,
                &app.available_models,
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
                    );
                    if let Some(row) = rows.get(app.modal_selected) {
                        app.active_model = row.id.clone();
                        app.input.model_label = row.label.clone();
                        if let Some(model_id) = row.id.as_ref() {
                            if let Some(session_id) = app.active_session_id {
                                app.pending_model_update = Some((session_id, model_id.clone()));
                            } else {
                                app.pending_new_session_model = Some(model_id.clone());
                            }
                        }
                    }
                }
                Some(TuiModal::Sessions) => {
                    let rows = modal_rows(
                        &TuiModal::Sessions,
                        &app.modal_filter,
                        &app.available_sessions,
                        &app.available_models,
                    );
                    if let Some(row) = rows.get(app.modal_selected) {
                        if row.label == NEW_SESSION_LABEL {
                            start_new_session(app);
                        } else {
                            // Existing session: the sentinel occupies row 0,
                            // so offset into the real session list by one.
                            if let Some(summary) =
                                sessions_rows(&app.available_sessions, &app.modal_filter)
                                    .get(app.modal_selected.saturating_sub(1))
                                    .cloned()
                            {
                                app.active_session_id = Some(summary.id);
                                app.pending_session_switch = Some(summary.id);
                                app.session_title = summary.title.clone();
                                app.active_model = None;
                                app.input.model_label.clear();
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

/// Handles the structured question modal independently of list-modal
/// navigation. Enter selects while editing and submits only from preview.
fn handle_question_key(app: &mut App, key: KeyEvent) {
    let question = match app.active_modal.as_mut() {
        Some(TuiModal::Question(question)) => question,
        _ => return,
    };

    match key.code {
        KeyCode::Esc => {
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
                app.active_modal = None;
                app.modal_filter.clear();
                app.modal_selected = 0;
            }
        }
        KeyCode::Enter => question.toggle_focused(),
        KeyCode::Backspace if !question.preview => {
            let _ = question.backspace();
        }
        KeyCode::Char(c)
            if !question.preview
                && !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
        {
            question.insert_char(c);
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
/// `"/rename My Title"`). Returns `true` if `content` started with `'/'`
/// (whether recognized or reported as an unknown command).
pub(crate) fn handle_slash_command(
    app: &mut App,
    content: &str,
    ws_sender: &crate::TuiWsSender,
) -> bool {
    let command = content
        .split_whitespace()
        .next()
        .and_then(|word| word.strip_prefix('/'));
    let is_slash = content.trim_start().starts_with('/');
    match command {
        Some("model") | Some("models") => {
            app.active_modal = Some(TuiModal::ModelPicker);
            app.modal_selected = 0;
            app.modal_filter.clear();
            true
        }
        Some("sessions") => {
            app.active_modal = Some(TuiModal::Sessions);
            app.modal_selected = 0;
            app.modal_filter.clear();
            true
        }
        Some("new") => {
            start_new_session(app);
            true
        }
        Some("overseer") => {
            app.active_modal = Some(TuiModal::Overseer);
            app.modal_selected = 0;
            app.modal_filter.clear();
            true
        }
        Some("help") => {
            app.active_modal = Some(TuiModal::Help);
            true
        }
        Some("clear") => {
            app.transcript.clear();
            true
        }
        Some("compact") => {
            trigger_compaction(app, ws_sender);
            true
        }
        Some("thinking") | Some("thoughts") => {
            toggle_thinking_expanded(app);
            true
        }
        Some("rename") => {
            let title = content
                .trim_start_matches('/')
                .strip_prefix("rename")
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
        Some(_) if is_slash => {
            app.transcript.push(TranscriptItem::System(format!(
                "Unknown command '{content}'. Type /help for available commands."
            )));
            true
        }
        _ => false,
    }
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
                        status: "running".to_string(),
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

/// Handles terminal mouse events: scroll wheel scrolls the transcript,
/// left-clicking on `+ Thought` / `- Thought` toggles its expanded state, and
/// left-clicking on a subagent delegation block opens that subagent session.
pub(crate) fn handle_mouse_event(app: &mut App, mouse: MouseEvent) {
    if app.active_modal.is_some() {
        return;
    }
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            if let SidePanelMode::Subagent(idx) = app.side_panel {
                if let Some(sub) = app.subagents.get(idx).cloned() {
                    if let Some(view) = app.subagent_views.get_mut(&sub.session_id) {
                        view.transcript.scroll_up(3);
                        return;
                    }
                }
            }
            app.transcript.scroll_up(3);
        }
        MouseEventKind::ScrollDown => {
            if let SidePanelMode::Subagent(idx) = app.side_panel {
                if let Some(sub) = app.subagents.get(idx).cloned() {
                    if let Some(view) = app.subagent_views.get_mut(&sub.session_id) {
                        view.transcript.scroll_down(3);
                        return;
                    }
                }
            }
            app.transcript.scroll_down(3);
        }
        MouseEventKind::Down(MouseButton::Left) => {
            // If currently inspecting a subagent, allow clicking `+ Thought`
            // inside the subagent's own transcript.
            if let SidePanelMode::Subagent(idx) = app.side_panel {
                if let Some(sub) = app.subagents.get(idx).cloned() {
                    if let Some(view) = app.subagent_views.get_mut(&sub.session_id) {
                        let mut widget = TranscriptWidget {
                            state: &mut view.transcript,
                            theme: &app.theme,
                            renderer: &app.renderer,
                            width: 80,
                            agent_label: &sub.agent,
                            model_label: &app.input.model_label,
                        };
                        if let Some(crate::widgets::transcript::TranscriptClick::ThinkingToggled(
                            t_idx,
                        )) = widget.handle_click_action(mouse.column, mouse.row)
                        {
                            if let Some(pending) = &mut view.pending_assistant {
                                if pending.transcript_index == t_idx {
                                    if let Some(thinking) = &mut pending.thinking {
                                        thinking.toggle_expand();
                                    }
                                }
                            }
                        }
                        return;
                    }
                }
            }

            let action = {
                let mut widget = TranscriptWidget {
                    state: &mut app.transcript,
                    theme: &app.theme,
                    renderer: &app.renderer,
                    width: 80,
                    agent_label: &app.input.agent_label,
                    model_label: &app.input.model_label,
                };
                widget.handle_click_action(mouse.column, mouse.row)
            };
            match action {
                Some(crate::widgets::transcript::TranscriptClick::ThinkingToggled(idx)) => {
                    if let Some(pending) = &mut app.pending_assistant {
                        if pending.transcript_index == idx {
                            if let Some(thinking) = &mut pending.thinking {
                                thinking.toggle_expand();
                            }
                        }
                    }
                }
                Some(crate::widgets::transcript::TranscriptClick::SubagentClicked {
                    agent_name,
                    prompt,
                    output,
                    is_error,
                    completed,
                    ordinal,
                }) => {
                    let target_idx = if ordinal < app.subagents.len() {
                        ordinal
                    } else if let Some(pos) =
                        app.subagents.iter().rposition(|s| s.agent == agent_name)
                    {
                        pos
                    } else {
                        let sid = mahcode_core::SessionId::new();
                        let status = if is_error {
                            "failed"
                        } else if completed {
                            "completed"
                        } else {
                            "running"
                        };
                        app.subagents.push(super::SubagentInfo {
                            session_id: sid,
                            agent: agent_name.clone(),
                            status: status.to_string(),
                        });
                        app.subagents.len() - 1
                    };
                    let sid = app.subagents[target_idx].session_id;
                    let view = app.subagent_views.entry(sid).or_default();
                    if view.transcript.items().is_empty() {
                        if let Some(p) = prompt.filter(|s| !s.trim().is_empty()) {
                            view.transcript.push(TranscriptItem::User(p));
                        }
                        if let Some(out) = output.filter(|s| !s.trim().is_empty()) {
                            view.transcript.push(TranscriptItem::Assistant {
                                content: out,
                                thinking: None,
                                tools: Vec::new(),
                                duration: None,
                            });
                        }
                    }
                    app.side_panel = SidePanelMode::Subagent(target_idx);
                }
                None => {}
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
) {
    app.subagents.push(super::SubagentInfo {
        session_id: child_session_id,
        agent: agent.clone(),
        status: "running".to_string(),
    });
    let mut prompt_text = None;
    if let Some(pending) = &app.pending_assistant {
        for tool in pending.tools.iter().rev() {
            if matches!(tool.card.tool_name.as_str(), "subagent" | "spawn_agent") {
                prompt_text = tool.card.subagent_prompt().map(str::to_string);
                break;
            }
        }
    }
    let view = app.subagent_views.entry(child_session_id).or_default();
    view.is_running = true;
    if view.transcript.items().is_empty() {
        if let Some(p) = prompt_text.filter(|s| !s.trim().is_empty()) {
            view.transcript.push(TranscriptItem::User(p));
        }
    }
}

/// Records completion of a child subagent.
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
        view.is_running = false;
    }
}

/// Routes live streaming events (`ThinkingDelta`, `TokenDelta`, `ToolStarted`,
/// `ToolCompleted`, `StepProgress`, `TurnCompleted`) belonging to a tracked
/// child subagent into its [`super::SubagentViewState`]. Returns `true` when
/// the event belonged to a child subagent and was consumed.
pub(crate) fn handle_subagent_event(app: &mut App, event: &SystemEvent) -> bool {
    let Some(sid) = super::event_session_id(event) else {
        return false;
    };
    if Some(sid) == app.active_session_id {
        return false;
    }
    if !app.subagents.iter().any(|s| s.session_id == sid) {
        return false;
    }
    let view = app.subagent_views.entry(sid).or_default();
    let ensure_child_pending =
        |view: &mut super::SubagentViewState, message_id: mahcode_core::MessageId| {
            if view
                .pending_assistant
                .as_ref()
                .map(|p| p.message_id != message_id)
                .unwrap_or(true)
            {
                if let Some(prev) = view.pending_assistant.as_mut() {
                    if let Some(thinking) = prev.thinking.take() {
                        prev.thinking = Some(thinking.finish());
                    }
                    let item = TranscriptItem::Assistant {
                        content: prev.content.clone(),
                        thinking: prev.thinking.clone(),
                        tools: prev.tools.iter().map(|t| t.card.clone()).collect(),
                        duration: None,
                    };
                    view.transcript.replace_at(prev.transcript_index, item);
                }
                view.transcript.push(TranscriptItem::Assistant {
                    content: String::new(),
                    thinking: None,
                    tools: Vec::new(),
                    duration: None,
                });
                let idx = view.transcript.items().len().saturating_sub(1);
                view.pending_assistant = Some(super::PendingAssistant {
                    message_id,
                    content: String::new(),
                    thinking: None,
                    tools: Vec::new(),
                    transcript_index: idx,
                    started_at: std::time::Instant::now(),
                });
            }
        };
    let refresh_child_pending = |view: &mut super::SubagentViewState| {
        if let Some(pending) = &view.pending_assistant {
            let item = TranscriptItem::Assistant {
                content: pending.content.clone(),
                thinking: pending.thinking.clone(),
                tools: pending.tools.iter().map(|t| t.card.clone()).collect(),
                duration: None,
            };
            view.transcript.replace_at(pending.transcript_index, item);
        }
    };

    match event {
        SystemEvent::ThinkingDelta {
            message_id, delta, ..
        } => {
            ensure_child_pending(view, *message_id);
            if let Some(pending) = &mut view.pending_assistant {
                match &mut pending.thinking {
                    Some(thinking) => thinking.thinking.push_str(delta),
                    None => {
                        pending.thinking = Some(crate::widgets::ThinkingState::new(delta.clone()))
                    }
                }
            }
            refresh_child_pending(view);
        }
        SystemEvent::TokenDelta {
            message_id, delta, ..
        } => {
            if !delta.is_empty() {
                ensure_child_pending(view, *message_id);
                if let Some(pending) = &mut view.pending_assistant {
                    pending.thinking = match pending.thinking.take() {
                        Some(t) if t.is_active => Some(t.finish()),
                        other => other,
                    };
                    pending.content.push_str(delta);
                }
                refresh_child_pending(view);
            }
        }
        SystemEvent::ToolStarted {
            message_id,
            call_id,
            tool_name,
            arguments,
            ..
        } => {
            ensure_child_pending(view, *message_id);
            if let Some(pending) = &mut view.pending_assistant {
                pending.thinking = match pending.thinking.take() {
                    Some(t) if t.is_active => Some(t.finish()),
                    other => other,
                };
                pending.tools.push(super::PendingTool {
                    call_id: call_id.clone(),
                    card: crate::widgets::ToolCardState {
                        tool_name: tool_name.clone(),
                        arguments: arguments.clone().unwrap_or(serde_json::Value::Null),
                        ..Default::default()
                    },
                });
            }
            refresh_child_pending(view);
        }
        SystemEvent::ToolCompleted {
            call_id,
            is_error,
            output,
            ..
        } => {
            if let Some(pending) = &mut view.pending_assistant {
                if let Some(tool) = pending.tools.iter_mut().find(|t| &t.call_id == call_id) {
                    tool.card.is_error = *is_error;
                    tool.card.completed = true;
                    if let Some(out) = output {
                        tool.card.output = Some(out.clone());
                    }
                }
            }
            refresh_child_pending(view);
        }
        SystemEvent::StepProgress { token_usage, .. } => {
            view.token_usage.input_tokens = view
                .token_usage
                .input_tokens
                .saturating_add(token_usage.input_tokens);
            view.token_usage.output_tokens = view
                .token_usage
                .output_tokens
                .saturating_add(token_usage.output_tokens);
            view.token_usage.reasoning_tokens = view
                .token_usage
                .reasoning_tokens
                .saturating_add(token_usage.reasoning_tokens);
        }
        SystemEvent::TurnCompleted { .. } => {
            view.is_running = false;
            if let Some(pending) = view.pending_assistant.take() {
                let thinking = pending.thinking.map(|t| t.finish());
                let item = TranscriptItem::Assistant {
                    content: pending.content,
                    thinking,
                    tools: pending.tools.into_iter().map(|t| t.card).collect(),
                    duration: Some(pending.started_at.elapsed()),
                };
                view.transcript.replace_at(pending.transcript_index, item);
            }
        }
        SystemEvent::ErrorOccurred { message, .. } => {
            view.is_running = false;
            view.transcript
                .push(TranscriptItem::System(format!("Error: {message}")));
        }
        _ => {}
    }
    true
}

/// Resets the TUI state for a brand-new session (`+ New session` or `/new`).
/// The active session id is cleared until the user sends their first message,
/// at which point the server lazily creates the session.
pub(crate) fn start_new_session(app: &mut App) {
    app.active_session_id = None;
    app.pending_new_session_model = None;
    app.active_model = app.configured_default_model.clone();
    app.input.model_label = app
        .active_model
        .as_deref()
        .and_then(|id| app.available_models.iter().find(|model| model.id == id))
        .map(|model| model.name.clone())
        .unwrap_or_default();
    app.pending_session_switch = None;
    app.session_title = "New session".to_string();
    app.session_token_usage = mahcode_core::TokenUsage::default();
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
    if lower.contains("claude")
        || lower.contains("sonnet")
        || lower.contains("haiku")
        || lower.contains("opus")
    {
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
