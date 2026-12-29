//! Subtle pulsing indicator dot (`1.4 s` ease-in-out, opacity `0.45 → 1.0 → 0.45`) with a soft
//! glow in the dot's own colour while active.

use rune::{Beat, Color, El, LoopSpec, Sequence, Shadow, el};

use super::{EASE_IN_OUT, PULSE_DOT_SECS, should_animate};

const PULSE_DOT_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.45),
    Beat::new(PULSE_DOT_SECS * 0.5)
        .opacity(1.0)
        .easing(EASE_IN_OUT),
    Beat::new(PULSE_DOT_SECS).opacity(0.45).easing(EASE_IN_OUT),
];

/// Circular dot of diameter `size` that glows and pulses smoothly while `active && !reduced_motion`.
/// Under reduced motion an active dot keeps its full glow without animating; a quiet dot has no glow.
pub fn pulse_dot(
    key: impl Into<String>,
    size: f32,
    color: Color,
    active: bool,
    reduced_motion: bool,
) -> El {
    let mut dot = el()
        .key(key.into())
        .w(size)
        .h(size)
        .shrink_by(0.0)
        .radius(size * 0.5)
        .fill(color);
    if active {
        dot = dot.box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 8.0,
            spread: 1.0,
            color: color.alpha(0.7),
            inset: false,
        });
    }
    if should_animate(active, reduced_motion) {
        dot.looping(LoopSpec::sequence(Sequence::new(PULSE_DOT_FRAMES)))
    } else {
        dot
    }
}
