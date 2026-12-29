//! Glowing indicator dot: the dot itself stays bright while its halo breathes (`1.4 s`
//! ease-in-out, blur `4 -> 12`, spread `0 -> 3`, alpha `0.35 -> 0.95`) in the dot's own colour.

use rune::{Color, El, LoopSpec, Shadow, ShadowBeat, ShadowSequence, el};

use super::{EASE_IN_OUT, PULSE_DOT_SECS, should_animate};

const PULSE_DOT_SHADOW: &[ShadowBeat] = &[
    ShadowBeat::new(0.0).blur(4.0).spread(0.0).alpha(0.35),
    ShadowBeat::new(PULSE_DOT_SECS * 0.5)
        .blur(12.0)
        .spread(3.0)
        .alpha(0.95)
        .easing(EASE_IN_OUT),
    ShadowBeat::new(PULSE_DOT_SECS)
        .blur(4.0)
        .spread(0.0)
        .alpha(0.35)
        .easing(EASE_IN_OUT),
];

/// Circular dot of diameter `size` that stays fully bright while its halo breathes when
/// `active && !reduced_motion`. Under reduced motion an active dot keeps a steady visible glow;
/// a quiet dot has no glow.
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
    if !active {
        return dot;
    }
    if should_animate(active, reduced_motion) {
        dot = dot
            .box_shadow(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 4.0,
                spread: 0.0,
                color,
                inset: false,
            })
            .looping(LoopSpec::shadow(
                ShadowSequence::new(PULSE_DOT_SHADOW).repeating(),
            ));
    } else {
        dot = dot.box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 8.0,
            spread: 1.5,
            color: color.alpha(0.70),
            inset: false,
        });
    }
    dot
}
