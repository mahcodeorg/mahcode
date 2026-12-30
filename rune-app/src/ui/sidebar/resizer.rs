//! Drag handle on the desktop sidebar's right edge.
//! Matches `frontend/src/components/layout/SidebarResizer.tsx`.

use rune::{Color, Cursor, Drag, El, Key, Phase, Tx, el, row};

use super::super::State;
use super::super::kit::{Theme, focusable};

pub const SIDEBAR_MIN: f32 = 220.0;
pub const SIDEBAR_MAX: f32 = 560.0;
pub const SIDEBAR_DEFAULT: f32 = 336.0;
pub const HANDLE_KEY: &str = "sidebar-resizer";
const KEY_STEP: f32 = 16.0;
const DOUBLE_CLICK_SECS: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeDrag {
    pub start_width: f32,
    pub last_width: f32,
}

/// Clamps `width` to `[SIDEBAR_MIN, SIDEBAR_MAX]` and keeps at least 480 px for the session column.
pub fn clamp_sidebar_width(width: f32, viewport: f32) -> f32 {
    let viewport_max = (viewport - 480.0).max(SIDEBAR_MIN);
    let max = SIDEBAR_MAX.min(viewport_max);
    if !width.is_finite() {
        return SIDEBAR_DEFAULT.min(max);
    }
    width.clamp(SIDEBAR_MIN, max).round()
}

impl State {
    /// Current sidebar width for `viewport`, clamped to valid bounds.
    pub fn sidebar_width(&self, viewport: f32) -> f32 {
        let base = self
            .sidebar
            .resize_drag
            .map(|d| d.last_width)
            .or_else(|| self.app_prefs.sidebar_width.map(f32::from))
            .unwrap_or(SIDEBAR_DEFAULT);
        clamp_sidebar_width(base, viewport)
    }

    /// Updates the sidebar width. `next == None` resets to default and clears the saved preference.
    /// `persist == false` previews a drag in progress without writing to disk.
    pub fn set_sidebar_width(&mut self, next: Option<f32>, persist: bool, viewport: f32) {
        let Some(next) = next else {
            self.sidebar.resize_drag = None;
            if self.app_prefs.sidebar_width.is_some() {
                self.app_prefs.sidebar_width = None;
                self.save();
            }
            return;
        };
        let clamped = clamp_sidebar_width(next, viewport);
        if !persist {
            match &mut self.sidebar.resize_drag {
                Some(drag) => drag.last_width = clamped,
                None => {
                    self.sidebar.resize_drag = Some(ResizeDrag {
                        start_width: clamped,
                        last_width: clamped,
                    });
                }
            }
            return;
        }
        self.sidebar.resize_drag = None;
        let current = clamp_sidebar_width(
            self.app_prefs
                .sidebar_width
                .map(f32::from)
                .unwrap_or(SIDEBAR_DEFAULT),
            viewport,
        );
        if (clamped - current).abs() >= 0.5 {
            self.app_prefs.sidebar_width = Some(clamped as u16);
            self.save();
        }
    }
}

fn handle_drag(st: &mut State, drag: &mut Drag, tx: &mut Tx, width: f32, viewport: f32) {
    match drag.phase {
        Phase::Down => {
            st.sidebar.resize_drag = Some(ResizeDrag {
                start_width: width,
                last_width: width,
            });
            tx.live_only();
        }
        Phase::Move => {
            let start = st.sidebar.resize_drag.map_or(width, |d| d.start_width);
            let next = clamp_sidebar_width(start + (drag.x - drag.start_x), viewport);
            let prev = st.sidebar.resize_drag.map_or(width, |d| d.last_width);
            if (next - prev).abs() < 0.5 {
                // Sub-pixel or clamped movement: skip relayout of the chat column.
                tx.live_only();
                return;
            }
            st.set_sidebar_width(Some(next), false, viewport);
        }
        Phase::Up => {
            let start = st.sidebar.resize_drag.map_or(width, |d| d.start_width);
            let next = if drag.cancelled() {
                start
            } else {
                clamp_sidebar_width(start + (drag.x - drag.start_x), viewport)
            };
            st.set_sidebar_width(Some(next), true, viewport);
        }
    }
}

/// 8 px drag handle pinned to the right edge of `sidebar-column`.
pub fn view(s: &State, theme: &Theme, width: f32, viewport: f32) -> El {
    let dragging = s.sidebar.resize_drag.is_some();
    let line_color = if dragging {
        theme.accent
    } else {
        Color::TRANSPARENT
    };
    focusable(row(), theme)
        .key(HANDLE_KEY)
        .pin(None, Some(0.0), Some(-4.0), Some(0.0))
        .w(8.0)
        .center()
        .role("separator")
        .label("Resize sidebar")
        .help("Drag to resize · double-click to reset")
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |st: &mut State, drag: &mut Drag, tx: &mut Tx| {
            handle_drag(st, drag, tx, width, viewport);
        })
        .on_press(move |st: &mut State, tx: &mut Tx| {
            let now = tx.clock();
            if st
                .sidebar
                .resize_last_click_at
                .is_some_and(|prev| now - prev <= DOUBLE_CLICK_SECS)
            {
                st.sidebar.resize_last_click_at = None;
                st.set_sidebar_width(None, true, viewport);
            } else {
                st.sidebar.resize_last_click_at = Some(now);
            }
        })
        .on_key(move |st: &mut State, ev, _tx: &mut Tx| match ev.key {
            Key::Left => {
                st.set_sidebar_width(Some(width - KEY_STEP), true, viewport);
                true
            }
            Key::Right => {
                st.set_sidebar_width(Some(width + KEY_STEP), true, viewport);
                true
            }
            Key::Home => {
                st.set_sidebar_width(None, true, viewport);
                true
            }
            _ => false,
        })
        .child(el().w(1.0).h_full().fill(line_color))
}
