//! Smooth height + opacity reveal matching `SlideIn.tsx` (300 ms ease-out).

use rune::{Anim, Curve, El, col};

use super::{EASE_OUT_SLIDE, SLIDE_SECS};

/// Exact open fraction (`0..=1`) at `elapsed_secs` using `300 ms` ease-out.
pub fn slide_in_fraction(elapsed_secs: f64, opening: bool, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return if opening { 1.0 } else { 0.0 };
    }
    let t = (elapsed_secs / f64::from(SLIDE_SECS)).clamp(0.0, 1.0) as f32;
    let eased = EASE_OUT_SLIDE.eval(t);
    if opening { eased } else { 1.0 - eased }
}

/// Reveals or collapses any child with matching 300 ms ease-out height and opacity motion.
/// Instant under reduced motion.
pub fn slide_in(key: impl Into<String>, visible: bool, reduced_motion: bool, child: El) -> El {
    let key = key.into();
    let anim: Anim = if reduced_motion {
        Anim::INSTANT
    } else {
        Curve::tween(SLIDE_SECS, EASE_OUT_SLIDE).into()
    };
    let fade = col()
        .key(format!("{key}-fade"))
        .w_full()
        .opacity(if visible { 1.0 } else { 0.0 })
        .opacity_motion(anim)
        .child(child);
    col()
        .key(key)
        .w_full()
        .animated_height_auto(visible, anim)
        .clip_rounded(0.0)
        .child(fade)
}
