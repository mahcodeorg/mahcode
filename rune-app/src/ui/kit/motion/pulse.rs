//! Subtle pulsing indicator dot (`1.4 s` ease-in-out, opacity `0.35 → 1.0 → 0.35`).

use rune::{Beat, Color, El, LoopSpec, Sequence, el};

use super::{EASE_IN_OUT, PULSE_DOT_SECS, should_animate};

const PULSE_DOT_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.35),
    Beat::new(PULSE_DOT_SECS * 0.5)
        .opacity(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(PULSE_DOT_SECS).opacity(0.35).easing(EASE_IN_OUT),
];

/// Circular dot of diameter `size` that pulses smoothly while `active && !reduced_motion`.
pub fn pulse_dot(
    key: impl Into<String>,
    size: f32,
    color: Color,
    active: bool,
    reduced_motion: bool,
) -> El {
    let dot = el()
        .key(key.into())
        .w(size)
        .h(size)
        .shrink_by(0.0)
        .radius(size * 0.5)
        .fill(color);
    if should_animate(active, reduced_motion) {
        dot.looping(LoopSpec::sequence(Sequence::new(PULSE_DOT_FRAMES)))
    } else {
        dot
    }
}
