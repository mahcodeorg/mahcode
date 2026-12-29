//! One-shot entrance for changing labels (`0.3 s` ease-out, opacity 0→1, `+4 px`→0).

use rune::{Beat, Color, El, Sequence, Transition, text};

use super::super::Theme;
use super::{EASE_OUT_SLIDE, STAGE_IN_SECS, should_animate};

const STAGE_IN_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 4.0),
    Beat::new(STAGE_IN_SECS)
        .opacity(1.0)
        .translate(0.0, 0.0)
        .easing(EASE_OUT_SLIDE),
];

/// Text easing in on `key` change without altering row height.
/// The old label is removed immediately so only the new text fades in.
pub fn stage_in(
    theme: &Theme,
    key: impl Into<String>,
    words: &str,
    font_size: f32,
    color: Color,
    reduced_motion: bool,
) -> El {
    let mut label = text(words.to_owned())
        .key(key.into())
        .font(theme.text(font_size, 400.0))
        .color(color)
        .truncate()
        .min_w(0.0)
        .transition(Transition::none());
    if should_animate(true, reduced_motion) {
        label = label.sequence(Sequence::new(STAGE_IN_FRAMES));
    }
    label
}
