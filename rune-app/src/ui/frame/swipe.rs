//! The decisions behind swiping the phone drawer open and closed, free of any view so they can
//! be tested alone. They follow `frontend/src/lib/drawerSwipe.ts` and `drawerSwipeGuard.ts`.

/// Finger travel (points) before a swipe commits to a direction (`SWIPE_SLOP_PX`).
pub const SLOP: f32 = 8.0;
/// Share of the drawer a slow release must be pulled past to commit.
pub const COMMIT_FRACTION: f32 = 0.4;
/// A flick faster than this (points per millisecond) commits whatever the distance.
pub const FLICK_VELOCITY: f32 = 0.4;
/// An opening swipe may start this far across the chat. Wider than the very edge on purpose:
/// the system's back gesture owns the outermost strip.
pub const OPEN_ZONE: f32 = 0.5;
/// How much further across than down a drag must go to count as sideways.
pub const SIDEWAYS_RATIO: f32 = 1.2;

/// A finger that stays this long (seconds) before it has moved far enough to tell is a long
/// press, not a swipe (`LONG_PRESS_MS` in `useDrawerSwipe.ts`).
pub const LONG_PRESS_SECS: f64 = 0.45;

/// Which way a swipe moves the drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Opening,
    Closing,
}

impl Direction {
    /// `+1.0` for a swipe to the right (opening), `-1.0` to the left (closing).
    pub fn sign(self) -> f32 {
        match self {
            Direction::Opening => 1.0,
            Direction::Closing => -1.0,
        }
    }
}

/// What a touch that has moved is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Not moved far enough to tell.
    Pending,
    /// A sideways drag in the drawer's direction: it follows the finger.
    Drag,
    /// Anything else: left to whatever is under the finger.
    Other,
}

/// `dx` and `dy` are the travel since the touch began.
pub fn intent(dx: f32, dy: f32, direction: Direction) -> Intent {
    if dx.hypot(dy) < SLOP {
        return Intent::Pending;
    }
    if dx * direction.sign() > 0.0 && dx.abs() > dy.abs() * SIDEWAYS_RATIO {
        Intent::Drag
    } else {
        Intent::Other
    }
}

/// Whether letting go commits the move. `travel` and `velocity` (points per millisecond) are
/// measured in the swipe's own direction, so a backward flick has a negative velocity.
pub fn commits(travel: f32, velocity: f32, width: f32) -> bool {
    if velocity <= -FLICK_VELOCITY {
        return false;
    }
    if velocity >= FLICK_VELOCITY && travel > SLOP {
        return true;
    }
    travel >= width * COMMIT_FRACTION
}

/// What the app knows about the touch, for [`guarded`].
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub direction: Direction,
    /// A finger; a mouse never moves the drawer.
    pub finger: bool,
    /// Where the touch began, across the area it began in.
    pub start_x: f32,
    pub area_width: f32,
    /// Some text is selected: dragging then moves the selection handles.
    pub text_selected: bool,
    /// A dialog, menu, picker or page sits over the chat: its own drags are not for the drawer.
    pub overlay_open: bool,
}

/// Whether the touch belongs to something else and the drawer must leave it alone.
///
/// The message box, sliders and sideways-scrolling code and tables are left alone by where the
/// gesture is installed and by Rune itself (a scrolling viewport that can still move sideways
/// keeps the drag); what is left to decide here is the rest of `sidebarSwipeGuard`.
pub fn guarded(touch: Touch) -> bool {
    if !touch.finger || touch.overlay_open {
        return true;
    }
    match touch.direction {
        Direction::Opening => touch.text_selected || touch.start_x > touch.area_width * OPEN_ZONE,
        Direction::Closing => false,
    }
}

/// The drawer's width: 92 % of the window (`w-[92vw] max-w-[480px]`), at most 480.
pub fn panel_width(window_width: f32) -> f32 {
    (window_width * 0.92).clamp(0.0, 480.0)
}

/// How far the drawer is out (`0.0` shut, `1.0` open) for a finger that has moved `dx`.
pub fn fraction(dx: f32, direction: Direction, width: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    let travel = (dx * direction.sign()).clamp(0.0, width);
    match direction {
        Direction::Opening => travel / width,
        Direction::Closing => 1.0 - travel / width,
    }
}
