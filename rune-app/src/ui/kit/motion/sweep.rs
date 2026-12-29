//! Soft horizontal light band sweeping across any bar or card.

use rune::{Color, El, LoopSpec, el};

use super::super::{Theme, radius};
use super::{EASE_IN_OUT, ROW_SWEEP_FAST_SECS, ROW_SWEEP_SECS, STAGE_SWEEP_SECS, should_animate};

/// Plain-data specification for [`sweep`].
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub seconds: f64,
    pub alpha: f32,
    pub is_bar: bool,
    pub active: bool,
    pub reduced_motion: bool,
}

impl Sweep {
    /// Indeterminate progress bar sweep (`.stage-sweep`, 2.4 s ease-in-out).
    pub const fn bar(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: STAGE_SWEEP_SECS,
            alpha: 1.0,
            is_bar: true,
            active,
            reduced_motion,
        }
    }

    /// Soft card highlight sweep (`.session-card-running`, 3.0 s ease-in-out, 12%).
    pub const fn row(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: ROW_SWEEP_SECS,
            alpha: 0.12,
            is_bar: false,
            active,
            reduced_motion,
        }
    }

    /// Faster active card sweep (`.session-card-activity`, 1.8 s ease-in-out, 18%).
    pub const fn row_fast(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: ROW_SWEEP_FAST_SECS,
            alpha: 0.18,
            is_bar: false,
            active,
            reduced_motion,
        }
    }
}

/// Passes a horizontal light band across `child`. Under reduced motion, bars show a calm 0.55
/// opacity band and rows show nothing.
pub fn sweep(theme: &Theme, spec: Sweep, color: Option<Color>, child: El) -> El {
    let tint = color.unwrap_or(theme.accent);
    let r = if spec.is_bar { radius::PILL } else { radius::M };
    let mut wrap = el().w_full().clip_rounded(r).child(child);
    if !spec.active {
        return wrap;
    }
    let animate = should_animate(true, spec.reduced_motion);
    if !animate {
        if spec.is_bar {
            wrap = wrap.child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(r)
                    .fill(tint)
                    .opacity(0.55),
            );
        }
        return wrap;
    }
    let band = if spec.is_bar {
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(r)
            .fill(tint)
    } else {
        el().absolute(0.0, 0.0).w_full().h_full().linear_gradient(
            90.0_f32.to_radians(),
            [
                (0.0, tint.alpha(0.0)),
                (0.5, tint.alpha(spec.alpha)),
                (1.0, tint.alpha(0.0)),
            ],
        )
    }
    .looping(LoopSpec::slide(spec.seconds, [-1.0, 0.0], [1.0, 0.0]).easing(EASE_IN_OUT));
    wrap.child(band)
}
