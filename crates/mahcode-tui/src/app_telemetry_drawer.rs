//! Telemetry drawer input routing and independent viewport state.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use super::{App, SidePanelMode, app_mouse, app_sessions_sidebar};

/// Rendered telemetry drawer geometry and its independent scroll position.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TelemetryDrawerViewport {
    pub(crate) area: Option<Rect>,
    pub(crate) scroll: usize,
    pub(crate) max_scroll: usize,
    pub(crate) content_height: u16,
}

impl App {
    /// Handles a terminal mouse event for the sidebar, drawer, or transcript.
    pub fn handle_mouse_event(&mut self, mouse: MouseEvent) {
        self.recent_paste = None;
        if self.active_modal.is_none() {
            match mouse.kind {
                MouseEventKind::Down(crossterm::event::MouseButton::Left)
                    if app_sessions_sidebar::handle_mouse(self, mouse.column, mouse.row) =>
                {
                    return;
                }
                MouseEventKind::ScrollUp
                    if app_sessions_sidebar::contains(self, mouse.column, mouse.row) =>
                {
                    app_sessions_sidebar::scroll(self, true);
                    return;
                }
                MouseEventKind::ScrollDown
                    if app_sessions_sidebar::contains(self, mouse.column, mouse.row) =>
                {
                    app_sessions_sidebar::scroll(self, false);
                    return;
                }
                _ => {}
            }
            if self.side_panel == SidePanelMode::Telemetry
                && matches!(mouse.kind, MouseEventKind::ScrollUp | MouseEventKind::ScrollDown)
            {
                let mut drawer = self
                    .telemetry_drawer
                    .lock()
                    .expect("telemetry drawer lock not poisoned");
                if drawer.area.is_some_and(|area| rect_contains(area, mouse.column, mouse.row)) {
                    scroll_drawer(&mut drawer, mouse.kind == MouseEventKind::ScrollUp, 3);
                    return;
                }
            }
        }
        app_mouse::handle_mouse_event(self, mouse);
    }

    /// Resets the drawer position when its project/session context changes.
    pub(crate) fn reset_telemetry_drawer_scroll(&mut self) {
        let mut drawer = self
            .telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned");
        drawer.area = None;
        drawer.scroll = 0;
        drawer.max_scroll = 0;
        drawer.content_height = 0;
    }
}

/// Page keys scroll the telemetry drawer; Up/Down remain transcript controls.
pub(super) fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    if app.side_panel != SidePanelMode::Telemetry {
        return false;
    }
    let up = match key.code {
        KeyCode::PageUp => true,
        KeyCode::PageDown => false,
        _ => return false,
    };
    let mut drawer = app
        .telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned");
    if drawer.area.is_none() {
        return false;
    }
    let page_step = usize::from(drawer.content_height.saturating_sub(1).max(1));
    scroll_drawer(&mut drawer, up, page_step);
    true
}

fn scroll_drawer(drawer: &mut TelemetryDrawerViewport, up: bool, amount: usize) {
    drawer.scroll = if up {
        drawer.scroll.saturating_sub(amount)
    } else {
        drawer.scroll.saturating_add(amount).min(drawer.max_scroll)
    };
}

fn rect_contains(area: Rect, x: u16, y: u16) -> bool {
    x >= area.x
        && x < area.x.saturating_add(area.width)
        && y >= area.y
        && y < area.y.saturating_add(area.height)
}
