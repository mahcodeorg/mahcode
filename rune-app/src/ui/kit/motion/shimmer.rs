//! Glyph-only text shimmer using Rune's counter-sliding clipped window pair.

use rune::{Color, El, LoopSpec, TextStyle, el, row, text};

use super::super::Theme;
use super::{EASE_LINEAR, SHIMMER_SECS, should_animate};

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
        .min_w(0.0);
    if !animate {
        return base;
    }
    let hi_color = spec.highlight.unwrap_or(theme.accent);
    // Keep window and inner text strictly identical in size using `row()` wrapping the text.
    let upper_text = text(words.to_owned())
        .key(format!("{}-hi", spec.key))
        .font(spec.font)
        .color(hi_color)
        .truncate()
        .min_w(0.0)
        .looping(LoopSpec::slide(SHIMMER_SECS, [-1.0, 0.0], [1.5, 0.0]).easing(EASE_LINEAR));
    let window = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_rounded(0.0)
        .mask_fade_x(0.32, 0.32)
        .a11y_hidden()
        .looping(LoopSpec::slide(SHIMMER_SECS, [1.0, 0.0], [-1.5, 0.0]).easing(EASE_LINEAR))
        .child(upper_text);
    row()
        .key(spec.key)
        .self_start()
        .min_w(0.0)
        .clip_rounded(0.0)
        .child(base)
        .child(window)
}
