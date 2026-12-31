//! General renderer-owned motion primitives shared across the app.
//!
//! Nothing here knows about domain concepts. This file holds only shared timing/easing constants,
//! shared helpers, and re-exports; each effect lives in its own file.

mod condense;
mod loading;
mod pulse;
mod shimmer;
mod slide_in;
mod snake_border;
mod snake_ring;
mod spinner;
mod stage_in;
mod sweep;

pub use condense::{Condense, CondenseStage, condense};
pub use loading::{LOADING_DELAY_SECS, loading_block, loading_line, loading_pane};
pub use pulse::pulse_dot;
pub use shimmer::{Shimmer, shimmer};
pub use slide_in::{slide_in, slide_in_fraction};
pub use snake_border::{SnakeBorder, snake_border};
pub use snake_ring::{RingVariant, SnakeRing, calm_ring_stops, snake_ring};
pub use spinner::spinner_ring;
pub use stage_in::stage_in;
pub use sweep::{Sweep, sweep};

use rune::{Color, El, LoopSpec, Shadow, col};

// ── Shared timing & easing constants ────────────────────────────────────────────────────────────
pub const SNAKE_SECS: f64 = 2.2;
pub const SNAKE_CALM_SECS: f64 = 4.2;
pub const SHIMMER_SECS: f64 = 2.2;
pub const SLIDE_SECS: f32 = 0.3;
pub const STAGE_IN_SECS: f64 = 0.3;
pub const STAGE_SWEEP_SECS: f64 = 2.4;
pub const ROW_SWEEP_SECS: f64 = 3.0;
pub const ROW_SWEEP_FAST_SECS: f64 = 1.8;
pub const SPINNER_SECS: f64 = 1.0;
pub const PULSE_DOT_SECS: f64 = 1.4;

pub const CONDENSE_WAIT_SECS: f64 = 3.6;
pub const CONDENSE_READ_SECS: f64 = 2.8;
pub const CONDENSE_THINK_SECS: f64 = 4.2;
pub const CONDENSE_WRITE_SECS: f64 = 4.0;
pub const CONDENSE_FINISH_SECS: f64 = 2.8;

pub const EASE_OUT_SLIDE: rune::Easing = rune::Easing::EASE_OUT;
pub const EASE_IN_OUT: rune::Easing = rune::Easing::EASE_IN_OUT;
pub const EASE_LINEAR: rune::Easing = rune::Easing::LINEAR;

/// Shared gate for respecting system Reduce Motion across every effect.
pub(crate) fn should_animate(active: bool, reduced_motion: bool) -> bool {
    active && !reduced_motion
}

/// Shared conic-gradient frame used by both [`snake_border`] and [`snake_ring`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn conic_frame(
    key: String,
    outer_radius: f32,
    line_width: f32,
    base_fill: Color,
    stops: &[(f32, Color)],
    seconds: f64,
    glow: Option<Shadow>,
    animate: bool,
    inner: El,
) -> El {
    let inner_radius = (outer_radius - line_width).max(0.0);
    let content = col()
        .w_full()
        .radius(inner_radius)
        .clip_rounded(inner_radius)
        .child(inner);
    if !animate {
        return col()
            .key(key)
            .padding(line_width)
            .radius(outer_radius)
            .fill(base_fill)
            .child(content);
    }
    let mut frame = col()
        .key(key)
        .padding(line_width)
        .radius(outer_radius)
        .clip_rounded(outer_radius)
        .fill(base_fill)
        .conic_gradient([0.5, 0.5], 0.0, stops)
        .looping(LoopSpec::conic_angle(seconds));
    if let Some(shadow) = glow {
        frame = frame.box_shadow(shadow);
    }
    frame.child(content)
}
