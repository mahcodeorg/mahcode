//! The phone drawer: the left menu over the chat below 900 px. State, gestures and the layer
//! that draws it. Moving it only changes `Live` values, so a swipe neither runs the view nor
//! lays the chat out again, and nothing here uses layers.

use std::cell::Cell;
use std::time::Duration;

use rune::{Color, Drag, El, Key, Live, Phase, Tween, Tx, WakeKey, col, el, row};

use super::swipe::{self, Direction, Touch};
use crate::ui::State;
use crate::ui::kit::Theme;
use crate::ui::overview::Place;

/// How dark the chat is behind the open drawer (`bg-black/40`).
pub const DIM: f32 = 0.4;
/// How long the drawer takes to slide all the way (`duration-200`).
pub const SLIDE_SECS: f32 = 0.2;
/// The shortest slide, for a drawer that is nearly there already.
const MIN_SLIDE_SECS: f32 = 0.08;
const SETTLE_WAKE: WakeKey = WakeKey::new(0x6472_6177_6572_u64);

/// A finger that holds the drawer.
#[derive(Clone, Copy, Debug)]
struct Gesture {
    direction: Direction,
    width: f32,
    /// When the finger came down, on the drag's own clock.
    started: f64,
    /// It has gone far enough sideways to be a swipe: a long press can no longer take it back.
    decided: bool,
}

/// The slide after a release or a button, until it has landed.
struct Settle {
    until: f64,
    x: Tween<[f32; 2]>,
    dim: Tween<Color>,
}

/// Where the drawer is.
pub struct Drawer {
    /// It is out, or sliding out. False while it slides back in.
    open: bool,
    /// It is in the view. False once it has slid away.
    mounted: bool,
    gesture: Option<Gesture>,
    settle: Option<Settle>,
    /// Some chat text is selected: an opening swipe then leaves it alone.
    text_selected: bool,
    /// The panel's offset from its open place: `[-width, 0]` shut, `[0, 0]` open.
    x: Live<[f32; 2]>,
    /// The colour of the backdrop.
    dim: Live<Color>,
    /// What the last view was drawn in, for a button that opens the drawer without a finger.
    window: Cell<(f32, bool)>,
}

impl Default for Drawer {
    fn default() -> Self {
        Self {
            open: false,
            mounted: false,
            gesture: None,
            settle: None,
            text_selected: false,
            x: Live::new([0.0, 0.0]),
            dim: Live::new(backdrop(0.0)),
            window: Cell::new((390.0, false)),
        }
    }
}

fn backdrop(fraction: f32) -> Color {
    Color::srgb_u8(0, 0, 0).alpha(DIM * fraction)
}

impl Drawer {
    /// Notes the window's width and whether motion is reduced, as the view saw them.
    pub fn observe(&self, window_width: f32, reduced_motion: bool) {
        self.window.set((window_width, reduced_motion));
    }

    /// The window's width as the last view saw it.
    pub fn window_width(&self) -> f32 {
        self.window.get().0
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// In the view: out, sliding or held by a finger.
    pub fn is_mounted(&self) -> bool {
        self.mounted
    }

    /// The drawer is out and still: the chat behind it takes no input.
    pub fn covers_chat(&self) -> bool {
        self.open && self.mounted && self.gesture.is_none() && self.settle.is_none()
    }

    /// A finger has hold of it.
    pub fn is_dragging(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn is_settling(&self) -> bool {
        self.settle.is_some()
    }

    /// Put away at once, with no slide: a chat was picked, or the server changed.
    pub fn reset(&mut self) {
        *self = Self {
            window: self.window.clone(),
            ..Self::default()
        };
    }

    fn place(&self, width: f32, fraction: f32) {
        self.x.snap([-width * (1.0 - fraction), 0.0]);
        self.dim.snap(backdrop(fraction));
    }

    /// Slides to `open` from where it is, over `secs`, or lands at once.
    fn slide_to(&mut self, open: bool, width: f32, from: f32, clock: f64, instant: bool) {
        self.open = open;
        self.mounted = true;
        let to = if open { 1.0 } else { 0.0 };
        let secs = (SLIDE_SECS * (to - from).abs()).max(MIN_SLIDE_SECS);
        if instant || (to - from).abs() < 0.001 {
            self.settle = None;
            self.place(width, to);
            self.mounted = open;
            return;
        }
        let at = |f: f32| [-width * (1.0 - f), 0.0];
        let span = Duration::from_secs_f32(secs);
        self.settle = Some(Settle {
            until: clock + f64::from(secs),
            x: Tween::linear(at(from), at(to), span),
            dim: Tween::linear(backdrop(from), backdrop(to), span),
        });
        // What the drawer rests at afterwards, for when the slide has ended.
        self.place(width, to);
    }
}

impl State {
    /// Puts the drawer away at once, with the row menu and fork dialog it may hold: they live in
    /// the drawer on a phone, and left in the state they would block every swipe.
    pub fn reset_drawer(&mut self) {
        self.end_touch_session_selection();
        self.drawer.reset();
        self.sidebar.menu = None;
        // A dialog waiting for its reply stays, to show what came of it.
        self.sidebar.bot_dialog.take_if(|f| !f.pending);
        self.sidebar.options_open = false;
        self.sidebar.bots_empty_open = false;
    }

    /// Opens the drawer with a slide.
    pub fn open_drawer(&mut self, tx: &mut Tx) {
        if self.drawer.open || self.drawer.gesture.is_some() {
            return;
        }
        crate::ui::sidebar::detail::close(self, tx);
        let clock = tx.clock();
        let (window_width, reduced_motion) = self.drawer.window.get();
        self.drawer.text_selected = false;
        let pw = swipe::panel_width(window_width);
        self.drawer.slide_to(true, pw, 0.0, clock, reduced_motion);
        self.arm_settle(tx);
        // The panel slides on its own live values; it must not also fade in as a new element
        // (that fade is a translucent layer over the whole chat).
        tx.instant();
        tx.focus_when_shown("drawer", false);
    }

    /// Closes the drawer with a slide.
    pub fn close_drawer(&mut self, tx: &mut Tx) {
        if !self.drawer.open || self.drawer.gesture.is_some() {
            return;
        }
        crate::ui::sidebar::detail::close(self, tx);
        self.end_touch_session_selection();
        self.sidebar.menu = None;
        self.sidebar.bot_dialog.take_if(|f| !f.pending);
        self.sidebar.options_open = false;
        self.sidebar.bots_empty_open = false;
        let clock = tx.clock();
        let (window_width, reduced_motion) = self.drawer.window.get();
        let pw = swipe::panel_width(window_width);
        self.drawer.slide_to(false, pw, 1.0, clock, reduced_motion);
        self.arm_settle(tx);
    }

    pub(in crate::ui) fn back_drawer(&mut self, tx: &mut Tx) {
        if !self.end_touch_session_selection() {
            self.close_drawer(tx);
        }
    }

    fn arm_settle(&mut self, tx: &mut Tx) {
        if let Some(settle) = &self.drawer.settle {
            tx.wake_at_key(SETTLE_WAKE, settle.until);
        }
    }

    /// Whether anything sits over the chat with drags of its own.
    pub fn overlay_open(&self) -> bool {
        self.app_settings.open
            || self.picker.open
            || self.combine.dialog.is_some()
            || self.handoff.dialog.is_some()
            || self.branches.open.is_some()
            || self.permission_picker.open
            || self.composer_more.is_some()
            || self.attach_menu.is_some()
            || self.viewer.is_some()
            || self.process_log.is_some()
            || self.sidebar.menu.is_some()
            || self.sidebar.session_menu.is_some()
            || self.tab_ui.menu.is_some()
            || self.tab_ui.new_menu
            || self.sidebar.options_open
            || self.sidebar.bot_dialog.is_some()
            || self.sidebar.session_dialog.is_some()
            || self.sidebar.space_menu.is_some()
            || self.sidebar.space_dialog.is_some()
            || self.sidebar.workspace_dialog.is_some()
            || self.sidebar.project_dialog.is_some()
            || self.overview.deleting.is_some()
            || self.session_card.file.is_some()
            || self.session_card.menu_open
            || !self.child_stack.is_empty()
    }

    /// A finger on the chat or on the open drawer.
    pub fn drawer_swipe(&mut self, drag: &Drag, tx: &mut Tx, direction: Direction) {
        let width = swipe::panel_width(drag.w);
        match drag.phase {
            Phase::Down => {
                // A menu left open on the wide layout is not on screen here unless its sheet is.
                if !self.overview.open_in(Place::Page) {
                    self.session_card.menu_open = false;
                }
                let touch = Touch {
                    direction,
                    finger: drag.touch(),
                    start_x: drag.start_x,
                    area_width: drag.w,
                    text_selected: self.drawer.text_selected,
                    overlay_open: self.overlay_open(),
                };
                // Another slide is on its way, or the drawer is already where this would take it.
                let pointless = self.drawer.settle.is_some()
                    || self.drawer.open == (direction == Direction::Opening);
                if pointless || swipe::guarded(touch) {
                    tx.live_only();
                    return;
                }
                let from = if direction == Direction::Opening {
                    0.0
                } else {
                    1.0
                };
                self.drawer.gesture = Some(Gesture {
                    direction,
                    width,
                    started: drag.time,
                    decided: false,
                });
                self.drawer.mounted = true;
                self.drawer.place(width, from);
                if direction == Direction::Closing {
                    tx.live_only();
                } else {
                    // The view that mounts the drawer must not fade it in.
                    tx.instant();
                }
            }
            Phase::Move => {
                let Some(mut held) = self.drawer.gesture else {
                    tx.live_only();
                    return;
                };
                if !held.decided {
                    if drag.time - held.started > swipe::LONG_PRESS_SECS {
                        // A long press that has not moved is the text's or the row's, not ours.
                        self.drawer.gesture = None;
                        let rest = if held.direction == Direction::Opening {
                            0.0
                        } else {
                            1.0
                        };
                        self.drawer.place(held.width, rest);
                        // Not live-only: the view takes the unmounted drawer away.
                        self.drawer.mounted = self.drawer.open;
                        return;
                    }
                    held.decided =
                        swipe::intent(drag.dx, drag.dy, held.direction) == swipe::Intent::Drag;
                    self.drawer.gesture = Some(held);
                }
                let f = swipe::fraction(drag.dx, held.direction, held.width);
                self.drawer.place(held.width, f);
                tx.live_only();
            }
            Phase::Up => {
                let Some(held) = self.drawer.gesture.take() else {
                    tx.live_only();
                    return;
                };
                let f = swipe::fraction(drag.dx, held.direction, held.width);
                let travel = (drag.dx * held.direction.sign()).clamp(0.0, held.width);
                // Points per millisecond along the swipe.
                let velocity = drag.velocity[0] * held.direction.sign() / 1000.0;
                let intent = swipe::intent(drag.dx, drag.dy, held.direction);
                let go = !drag.cancelled()
                    && intent == swipe::Intent::Drag
                    && swipe::commits(travel, velocity, held.width);
                let open = match held.direction {
                    Direction::Opening => go,
                    Direction::Closing => !go,
                };
                self.drawer.text_selected = false;
                if !open {
                    self.end_touch_session_selection();
                }
                self.drawer.slide_to(open, held.width, f, tx.clock(), false);
                self.arm_settle(tx);
            }
        }
    }

    /// Once a slide has landed: lets the drawer rest, or take away what slid out of sight.
    pub fn poll_drawer(&mut self, clock: f64, tx: &mut Tx) -> bool {
        // The window grew past the phone layout: the drawer has no place there, and must not
        // be open again when it shrinks back.
        if self.drawer.window_width() >= crate::ui::NARROW
            && (self.drawer.open || self.drawer.mounted || self.drawer.gesture.is_some())
        {
            self.reset_drawer();
            return true;
        }
        let Some(settle) = &self.drawer.settle else {
            return false;
        };
        if clock < settle.until {
            tx.wake_at_key(SETTLE_WAKE, settle.until);
            return false;
        }
        self.drawer.settle = None;
        if !self.drawer.open {
            self.drawer.mounted = false;
        }
        true
    }

    /// The selection in the chat started or cleared.
    pub fn drawer_text_selection(&mut self, started: bool, cleared: bool) {
        if started {
            self.drawer.text_selected = true;
        } else if cleared {
            self.drawer.text_selected = false;
        }
    }
}

/// Wraps what an opening swipe may start on: it claims a sideways drag of a finger and leaves
/// everything else (scrolling up and down, presses, the message box if it is left out) alone.
pub fn swipe_zone(zone: El) -> El {
    zone.claims_drag_axis(true)
        .claims_drag_axis_ratio(swipe::SIDEWAYS_RATIO)
        .on_drag(|s: &mut State, drag, tx| s.drawer_swipe(drag, tx, Direction::Opening))
        .on_selection_change(|s: &mut State, change, tx| {
            s.drawer_text_selection(change.started(), change.cleared());
            tx.live_only();
        })
}

/// The drawer layer: a dimmed backdrop and the panel. Put it last in the area it covers.
pub fn layer(
    s: &State,
    theme: &Theme,
    window_width: f32,
    lights_room: f32,
    content: El,
) -> Option<El> {
    if !s.drawer.mounted {
        return None;
    }
    let pw = swipe::panel_width(window_width);
    // Under a finger the panel is where the finger leaves it; sliding it follows its tween;
    // at rest it stays where it was put.
    let sliding = match (&s.drawer.gesture, &s.drawer.settle) {
        (None, Some(settle)) => Some(settle),
        _ => None,
    };
    // The dim stays put, from the open panel's right edge to the window's: it does not move with
    // the panel and never lies under it. A translucent fill that a moving fill overlaps is drawn
    // by Rune as a layer, and so is one that moves; while the panel is still coming out, the
    // strip between its edge and the dim shows the chat undimmed.
    let backdrop = el()
        .key("drawer-backdrop")
        .absolute(pw, 0.0)
        .w_full()
        .h_full()
        .on_press(|st: &mut State, tx: &mut Tx| st.close_drawer(tx));
    let backdrop = match sliding {
        Some(settle) => backdrop.live_fill(&settle.dim),
        None => backdrop.live_fill(&s.drawer.dim),
    };
    let panel = col()
        .key("drawer-panel")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(pw)
        .pl(theme.insets.left)
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
        .role("dialog")
        .label("Menu");
    let panel = match sliding {
        Some(settle) => panel.live_offset(&settle.x),
        None => panel.live_offset(&s.drawer.x),
    };
    let panel = panel
        .children((lights_room > 0.0).then(|| el().h(lights_room).shrink_by(0.0)))
        .child(content.grow(1.0).min_h(0.0));
    Some(
        row()
            .key("drawer")
            .focusable(true)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .claims_drag_axis(true)
            .claims_drag_axis_ratio(swipe::SIDEWAYS_RATIO)
            .on_drag(|s: &mut State, drag, tx| s.drawer_swipe(drag, tx, Direction::Closing))
            .on_key(|s: &mut State, ev, tx| {
                if ev.key == Key::Escape {
                    s.back_drawer(tx);
                    return true;
                }
                false
            })
            .child(backdrop)
            .child(panel),
    )
}
