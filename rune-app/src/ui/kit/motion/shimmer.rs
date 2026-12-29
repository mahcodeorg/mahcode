//! Glyph-only text shimmer using Rune's counter-sliding clipped window pair.

use rune::{Color, El, LoopSpec, TextStyle, el, row, text};

use super::super::Theme;
use super::{EASE_LINEAR, SHIMMER_SECS, should_animate};

/// Width of the highlight's soft edges.
const EDGE: f32 = 40.0;

/// Plain-data specification for [`shimmer`].
#[derive(Clone, Debug)]
pub struct Shimmer {
    pub key: String,
    pub font: TextStyle,
    pub color: Option<Color>,
    pub highlight: Option<Color>,
    pub active: bool,
    pub reduced_motion: bool,
}

/// Renders text with a highlight band sweeping right-to-left **only inside the glyphs**.
///
/// The upper copy sits inside a feathered clipped window sliding `[1.0, 0.0] → [-1.5, 0.0]`
/// while its only child counter-slides `[-1.0, 0.0] → [1.5, 0.0]`. Both elements share the
/// exact same laid-out width (tightly matching `base`), so the letters stay aligned to the pixel
/// throughout the loop. The upper copy is hidden from screen readers.
pub fn shimmer(theme: &Theme, spec: Shimmer, words: &str) -> El {
    let animate = should_animate(spec.active, spec.reduced_motion);
    let base_color = if animate {
        spec.color.unwrap_or(theme.muted)
    } else if spec.reduced_motion {
        spec.color.unwrap_or(theme.fg)
    } else {
        spec.color.unwrap_or(theme.muted)
    };
    let base = text(words.to_owned())
        .key(format!("{}-base", spec.key))
        .font(spec.font)
        .color(base_color)
        .truncate()
        .min_w(0.0)
        .shrink_by(1.0);
    if !animate {
        return base;
    }
    let hi_color = spec.highlight.unwrap_or(theme.accent);
    // The clipped highlight window is half the text's width with soft edges of `EDGE` points.
    // `mask_fade_x` or `clip_rounded` here would draw a layer, and one layer makes Rune redraw
    // the whole window on every frame.
    // Because the window is 0.5×W wide, its slide fractions are 2× the text's path:
    //   window:     [+2.0, 0.0] → [-3.0, 0.0]  (= +1.0×W → -1.5×W)
    //   upper_text: [-1.0, 0.0] → [+1.5, 0.0]  (= -1.0×W → +1.5×W)
    // so the letters stay pixel-aligned throughout the 2.2 s loop.
    let upper_text = text(words.to_owned())
        .key(format!("{}-hi", spec.key))
        .font(spec.font)
        .color(hi_color)
        .truncate()
        .w_frac(2.0)
        .min_w(0.0)
        .shrink_by(0.0)
        .looping(LoopSpec::slide(SHIMMER_SECS, [-1.0, 0.0], [1.5, 0.0]).easing(EASE_LINEAR));
    let window = row()
        .key(format!("{}-win", spec.key))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .clip_fade_x(EDGE)
        .a11y_hidden()
        .looping(LoopSpec::slide(SHIMMER_SECS, [2.0, 0.0], [-3.0, 0.0]).easing(EASE_LINEAR))
        .child(upper_text);
    let overlay = row()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_fade_x(0.0)
        .a11y_hidden()
        .child(window)
        .child(el().grow(1.0).min_w(0.0));
    row()
        .key(spec.key)
        .self_start()
        .min_w(0.0)
        .max_w_full()
        .shrink_by(1.0)
        .clip_fade_x(0.0)
        .child(base)
        .child(overlay)
}
