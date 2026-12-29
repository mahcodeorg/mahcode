//! 12-step spinner ring (`1 s` per turn).

use rune::{Color, El, LoopSpec, el};

use super::super::{Theme, radius};
use super::{SPINNER_SECS, should_animate};

/// A ring spinning in 12 discrete steps; stands still under reduced motion.
pub fn spinner_ring(theme: &Theme, dim: f32, color: Color, reduced_motion: bool) -> El {
    let stops = [
        (0.0, color),
        (0.25, color),
        (0.26, color.alpha(0.22)),
        (1.0, color.alpha(0.22)),
    ];
    let inner_dim = (dim - 4.0).max(2.0);
    let mut ring = el()
        .size(dim, dim)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .clip_rounded(radius::PILL)
        .conic_gradient([0.5, 0.5], 0.0, stops);
    if should_animate(true, reduced_motion) {
        ring = ring.looping(LoopSpec::conic_angle(SPINNER_SECS).fps(12.0));
    }
    ring.child(
        el().absolute(2.0, 2.0)
            .size(inner_dim, inner_dim)
            .radius(radius::PILL)
            .fill(theme.panel),
    )
}
