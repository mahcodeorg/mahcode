//! A phone bottom sheet: dimmed backdrop, rounded top, grab handle, swipe-down to close
//! (with velocity), and keyboard-aware height. Uses `Live` offset and backdrop colour so a
//! drag repaints only the sheet and dim without laying out the window or creating layers.

use std::time::Duration;

use rune::{Color, Drag, El, Live, Phase, Tween, Tx, WakeKey, col, el, row};

use super::Theme;

/// Backdrop darkness (`bg-black/40`).
pub const DIM: f32 = 0.4;
/// Settle animation duration (`duration-200`).
pub const SLIDE_SECS: f32 = 0.2;
/// Finger travel (px) before a gesture commits (`SWIPE_SLOP_PX`).
const SWIPE_SLOP: f32 = 8.0;
/// Release past this fraction of the sheet height closes it (`DISMISS_FRACTION`).
const DISMISS_FRACTION: f32 = 0.25;
/// Cap on the distance threshold (`DISMISS_MAX_PX`).
const DISMISS_MAX: f32 = 140.0;
/// Downward flick faster than this (px/ms) closes regardless of distance (`DISMISS_VELOCITY`).
const DISMISS_VELOCITY: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
struct Gesture {
    height: f32,
    decided: bool,
    anchor_dy: f32,
}

struct Settle {
    until: f64,
    offset: Tween<[f32; 2]>,
    dim: Tween<Color>,
}

/// Live state for one bottom sheet.
pub struct SheetState {
    open: bool,
    mounted: bool,
    gesture: Option<Gesture>,
    settle: Option<Settle>,
    offset: Live<[f32; 2]>,
    dim: Live<Color>,
    wake_key: WakeKey,
}

impl SheetState {
    pub fn new(wake_id: u64) -> Self {
        Self {
            open: false,
            mounted: false,
            gesture: None,
            settle: None,
            offset: Live::new([0.0, 0.0]),
            dim: Live::new(backdrop(0.0)),
            wake_key: WakeKey::new(wake_id),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_mounted(&self) -> bool {
        self.mounted
    }

    pub fn is_dragging(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn is_settling(&self) -> bool {
        self.settle.is_some()
    }

    pub fn open(&mut self) {
        self.open = true;
        self.mounted = true;
        self.gesture = None;
        self.settle = None;
        self.offset.snap([0.0, 0.0]);
        self.dim.snap(backdrop(1.0));
    }

    pub fn close_now(&mut self) {
        self.open = false;
        self.mounted = false;
        self.gesture = None;
        self.settle = None;
        self.offset.snap([0.0, 0.0]);
        self.dim.snap(backdrop(0.0));
    }

    pub fn set_open(&mut self, open: bool) {
        if open {
            self.open();
        } else {
            self.close_now();
        }
    }

    pub fn on_drag(&mut self, drag: &Drag, tx: &mut Tx, reduced_motion: bool) {
        match drag.phase {
            Phase::Down => {
                if self.settle.is_some() || !self.open {
                    tx.live_only();
                    return;
                }
                self.gesture = Some(Gesture {
                    height: drag.h.max(1.0),
                    decided: false,
                    anchor_dy: 0.0,
                });
                tx.live_only();
            }
            Phase::Move => {
                let Some(mut g) = self.gesture else {
                    tx.live_only();
                    return;
                };
                if !g.decided {
                    let dist = (drag.dx * drag.dx + drag.dy * drag.dy).sqrt();
                    if dist < SWIPE_SLOP {
                        tx.live_only();
                        return;
                    }
                    if drag.dy > 0.0 && drag.dy > drag.dx.abs() {
                        g.decided = true;
                        g.anchor_dy = drag.dy;
                        self.gesture = Some(g);
                    } else {
                        self.gesture = None;
                        tx.live_only();
                        return;
                    }
                }
                let dy = (drag.dy - g.anchor_dy).max(0.0);
                self.offset.snap([0.0, dy]);
                let frac = (1.0 - dy / g.height).clamp(0.0, 1.0);
                self.dim.snap(backdrop(frac));
                tx.live_only();
            }
            Phase::Up => {
                let Some(g) = self.gesture.take() else {
                    tx.live_only();
                    return;
                };
                // Never claimed (handed to a scroll, or let go within the slop): nothing moved.
                if !g.decided {
                    tx.live_only();
                    return;
                }
                let dy = (drag.dy - g.anchor_dy).max(0.0);
                let velocity = drag.velocity[1] / 1000.0;
                let threshold = (g.height * DISMISS_FRACTION).clamp(48.0, DISMISS_MAX);
                let dismiss = !drag.cancelled()
                    && ((velocity >= DISMISS_VELOCITY && dy > SWIPE_SLOP) || dy >= threshold);
                if reduced_motion {
                    if dismiss {
                        self.close_now();
                    } else {
                        self.offset.snap([0.0, 0.0]);
                        self.dim.snap(backdrop(1.0));
                        tx.live_only();
                    }
                    return;
                }
                let (to_y, to_dim) = if dismiss {
                    self.open = false;
                    (g.height + 40.0, 0.0)
                } else {
                    self.open = true;
                    (0.0, 1.0)
                };
                let from_dim = (1.0 - dy / g.height).clamp(0.0, 1.0);
                let span = Duration::from_secs_f32(SLIDE_SECS);
                let until = tx.clock() + f64::from(SLIDE_SECS);
                self.settle = Some(Settle {
                    until,
                    offset: Tween::linear([0.0, dy], [0.0, to_y], span),
                    dim: Tween::linear(backdrop(from_dim), backdrop(to_dim), span),
                });
                self.offset.snap([0.0, to_y]);
                self.dim.snap(backdrop(to_dim));
                // One rebuild (not `live_only`): the view binds the tweens.
                tx.wake_at_key(self.wake_key, until);
            }
        }
    }

    /// Ends a settle animation. Returns `true` then, so the view unmounts a closed sheet, or binds
    /// an open one back to the live values the next drag moves.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(settle) = &self.settle else {
            return false;
        };
        if clock < settle.until {
            tx.wake_at_key(self.wake_key, settle.until);
            return false;
        }
        self.settle = None;
        self.mounted = self.open;
        true
    }
}

fn backdrop(fraction: f32) -> Color {
    Color::srgb_u8(0, 0, 0).alpha(DIM * fraction)
}

/// Height the grab handle takes off [`max_height`] for the content under it.
pub const GRABBER_HEIGHT: f32 = 16.0;

/// Maximum height of a phone bottom sheet given the window height and safe/keyboard insets.
pub fn max_height(window_height: f32, theme: &Theme) -> f32 {
    if theme.insets.keyboard > 0.0 {
        (window_height - theme.insets.keyboard - theme.insets.top.max(16.0)).max(120.0)
    } else {
        let available = (window_height - theme.insets.top.max(16.0)).max(120.0);
        available.min((window_height * 0.85).max(120.0))
    }
}

/// Centered drag handle (`h-1 w-9` pill, `pt-2 pb-1`).
pub fn grabber(theme: &Theme, key: &str) -> El {
    row()
        .key(format!("{key}-grabber"))
        .w_full()
        .pt(8.0)
        .pb(4.0)
        .shrink_by(0.0)
        .center()
        .child(el().size(36.0, 4.0).radius(2.0).fill(theme.fg.alpha(0.25)))
}

/// Renders the bottom sheet over the chat if mounted. Put it after the chat in the phone view.
#[allow(clippy::too_many_arguments)]
pub fn view<S: 'static>(
    state: &SheetState,
    theme: &Theme,
    key: &str,
    label: &str,
    strip_h: f32,
    content: El,
    on_close: fn(&mut S),
    on_drag: impl Fn(&mut S, &mut Drag, &mut Tx) + 'static,
) -> Option<El> {
    if !state.is_mounted() {
        return None;
    }
    let settling = match (&state.gesture, &state.settle) {
        (None, Some(s)) => Some(s),
        _ => None,
    };
    let mut backdrop_el = el()
        .key(format!("{key}-backdrop"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full();
    if strip_h <= 0.0 {
        backdrop_el = backdrop_el.on_press(on_close);
    }
    let backdrop_el = match settling {
        Some(s) => backdrop_el.live_fill(&s.dim),
        None => backdrop_el.live_fill(&state.dim),
    };
    // Keep the Mac titlebar strip free of a press target so the window buttons stay usable.
    let backdrop_hit = (strip_h > 0.0).then(|| {
        el().key(format!("{key}-backdrop-hit"))
            .pin(Some(0.0), Some(strip_h), Some(0.0), Some(0.0))
            .on_press(on_close)
    });
    let bottom_pad = if theme.insets.keyboard == 0.0 {
        theme.insets.bottom
    } else {
        0.0
    };
    let mut sheet = col()
        .key(key.to_owned())
        .w_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .pl(theme.insets.left)
        .pr(theme.insets.right)
        .pb(bottom_pad)
        .fill(theme.panel)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.6))
        .role("dialog")
        .label(label.to_owned())
        .modal_tx(true, move |s: &mut S, _| on_close(s))
        // Also from a pressable child; a scroll that can still move that way goes first.
        .claims_drag_axis(false)
        .on_drag(on_drag)
        .child(grabber(theme, key))
        .child(content);
    sheet.vis.set_radii([16.0, 16.0, 0.0, 0.0]);
    let sheet = match settling {
        Some(s) => sheet.live_offset(&s.offset),
        None => sheet.live_offset(&state.offset),
    };
    Some(
        col()
            .key(format!("{key}-layer"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pb(theme.insets.keyboard)
            .child(backdrop_el)
            .children(backdrop_hit)
            .child(el().grow(1.0).min_h(0.0))
            .child(sheet),
    )
}
