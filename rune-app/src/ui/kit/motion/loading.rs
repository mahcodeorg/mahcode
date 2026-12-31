//! The one loading look: the spinner ring with its label, fading in after a short wait so that a
//! load that ends quickly never flashes.
//!
//! Reuses [`spinner_ring`] and [`shimmer`] (same timing as the web `.spinner-ring` and
//! `.shimmer-text`); nothing here adds a timing of its own besides the entrance. The entrance is a
//! one-shot opacity sequence that holds its last pose, so nothing keeps drawing once it is over,
//! and under reduced motion the ring stands still, the label is plain and everything shows at once.

use rune::{Beat, El, Sequence, col, row, text};

use super::super::{Theme, size, space};
use super::shimmer::shimmer_wrapped;
use super::{EASE_OUT_SLIDE, STAGE_IN_SECS, Shimmer, should_animate, spinner_ring};

/// How long a load may take before its mark starts to fade in.
pub const LOADING_DELAY_SECS: f64 = 0.18;

const FADE_IN: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(LOADING_DELAY_SECS).opacity(0.0),
    Beat::new(LOADING_DELAY_SECS + STAGE_IN_SECS)
        .opacity(1.0)
        .easing(EASE_OUT_SLIDE),
];

/// Fades `block` in after [`LOADING_DELAY_SECS`]; shows it at once under reduced motion.
fn delayed(block: El, reduced_motion: bool) -> El {
    if should_animate(true, reduced_motion) {
        block.sequence(Sequence::new(FADE_IN))
    } else {
        block
    }
}

/// The ring above the shimmering label, without any sizing of its own (for dialogs and cards).
pub fn loading_block(theme: &Theme, key: &str, label: &str, reduced_motion: bool) -> El {
    let words = shimmer_wrapped(
        theme,
        Shimmer {
            key: format!("{key}-label"),
            font: theme.text(size::UI, 450.0),
            color: Some(theme.muted),
            highlight: Some(theme.fg),
            active: true,
            reduced_motion,
        },
        label,
    );
    let block = col()
        .key(key.to_owned())
        .w_full()
        .gap(space::M)
        .center()
        .role("status")
        .label(label.to_owned())
        .child(spinner_ring(theme, 20.0, theme.muted, reduced_motion).key(format!("{key}-ring")))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .justify_center()
                .child(words.a11y_hidden()),
        );
    delayed(block, reduced_motion)
}

/// [`loading_block`] in the middle of a pane, placed like [`super::super::centered_note`].
pub fn loading_pane(theme: &Theme, key: &str, label: &str, reduced_motion: bool) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .padding(space::XL)
        .child(loading_block(theme, key, label, reduced_motion))
}

/// A small ring and the label on one line, for loads inside a section or a list.
pub fn loading_line(theme: &Theme, key: &str, label: &str, reduced_motion: bool) -> El {
    let line = row()
        .key(key.to_owned())
        .gap(space::S)
        .center_y()
        .min_w(0.0)
        .role("status")
        .label(label.to_owned())
        .child(spinner_ring(theme, 12.0, theme.muted, reduced_motion).key(format!("{key}-ring")))
        .child(
            text(label.to_owned())
                .key(format!("{key}-label"))
                .font(theme.text(size::SMALL, 400.0))
                .a11y_hidden()
                .color(theme.muted)
                .truncate()
                .min_w(0.0)
                .shrink_by(1.0),
        );
    delayed(line, reduced_motion)
}
