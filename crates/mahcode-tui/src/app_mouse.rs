//! Mouse selection and click routing for the TUI transcript.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use crate::app::{App, SidePanelMode};
use crate::{TranscriptItem, TranscriptWidget};

pub(crate) fn handle_mouse_event(app: &mut App, mouse: MouseEvent) {
    if app.active_modal.is_some() {
        return;
    }
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            app.pending_mouse_down = Some(mouse);
            if let Some(transcript) = active_transcript(app) {
                if !transcript.begin_selection(mouse.column, mouse.row) {
                    transcript.cancel_selection();
                }
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            if let Some(transcript) = active_transcript(app) {
                transcript.update_selection(mouse.column, mouse.row);
            }
        }
        MouseEventKind::Up(MouseButton::Left) => {
            let down = app.pending_mouse_down.take();
            let transcript = active_transcript(app);
            let was_dragging = transcript.is_some_and(|state| state.selection_is_dragging());
            let moved =
                down.is_some_and(|start| (start.column, start.row) != (mouse.column, mouse.row));
            let copied =
                transcript.and_then(|state| state.finish_selection(mouse.column, mouse.row));
            if let Some(text) = copied {
                app.copy_text_to_clipboard(&text);
            } else if !was_dragging || !moved {
                if let Some(mut click) = down {
                    click.kind = MouseEventKind::Down(MouseButton::Left);
                    handle_transcript_mouse_event(app, click);
                }
            }
        }
        _ => handle_transcript_mouse_event(app, mouse),
    }
}

/// Handles transcript scrolling and clicks on transcript controls/delegations.
fn handle_transcript_mouse_event(app: &mut App, mouse: MouseEvent) {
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
                        match widget.handle_click_action(mouse.column, mouse.row) {
                            Some(crate::widgets::transcript::TranscriptClick::ThinkingToggled(
                                t_idx,
                            )) => {
                                if let Some(pending) = &mut view.pending_assistant {
                                    if pending.transcript_index == t_idx {
                                        if let Some(thinking) = &mut pending.thinking {
                                            thinking.toggle_expand();
                                        }
                                    }
                                }
                            }
                            Some(crate::widgets::transcript::TranscriptClick::ToolToggled {
                                item_index,
                                tool_index,
                            }) => {
                                if let Some(pending) = &mut view.pending_assistant {
                                    if pending.transcript_index == item_index {
                                        if let Some(tool) = pending.tools.get_mut(tool_index) {
                                            tool.card.toggle_expand();
                                        }
                                    }
                                }
                            }
                            _ => {}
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
                Some(crate::widgets::transcript::TranscriptClick::ToolToggled {
                    item_index,
                    tool_index,
                }) => {
                    if let Some(pending) = &mut app.pending_assistant {
                        if pending.transcript_index == item_index {
                            if let Some(tool) = pending.tools.get_mut(tool_index) {
                                tool.card.toggle_expand();
                            }
                        }
                    }
                }
                Some(crate::widgets::transcript::TranscriptClick::SubagentClicked {
                    child_session_id,
                    agent_name,
                    prompt,
                    output,
                    is_error,
                    completed,
                }) => {
                    let target_idx = child_session_id.map(|sid| {
                        if let Some(index) = app
                            .subagents
                            .iter()
                            .position(|subagent| subagent.session_id == sid)
                        {
                            return index;
                        }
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
                    });
                    let Some(target_idx) = target_idx else {
                        app.status_hint = Some(
                            "This subagent card has no linked child session history".to_string(),
                        );
                        app.status_hint_ttl = super::STATUS_HINT_TTL;
                        return;
                    };
                    let sid = app.subagents[target_idx].session_id;
                    let view = app.subagent_views.entry(sid).or_default();
                    if view.transcript.items().is_empty() {
                        if let Some(prompt) = prompt.filter(|text| !text.trim().is_empty()) {
                            view.transcript.push(TranscriptItem::User(prompt));
                        }
                        if let Some(output) = output.filter(|text| !text.trim().is_empty()) {
                            view.transcript.push(TranscriptItem::Assistant {
                                content: output,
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

fn active_transcript(app: &App) -> Option<&crate::widgets::TranscriptState> {
    if let SidePanelMode::Subagent(index) = app.side_panel {
        let subagent = app.subagents.get(index)?;
        return app
            .subagent_views
            .get(&subagent.session_id)
            .map(|view| &view.transcript);
    }
    Some(&app.transcript)
}
