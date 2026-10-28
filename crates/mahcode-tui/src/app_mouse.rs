//! Mouse selection and click routing for the TUI transcript.

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

use crate::app::{App, SidePanelMode};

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
                    super::app_modal::handle_mouse_event(app, click);
                }
            }
        }
        _ => super::app_modal::handle_mouse_event(app, mouse),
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
