//! Glyph-only text shimmer using stationary gradient-filled text copies faded in sequence.

use std::f32::consts::FRAC_PI_2;

use rune::{Color, Cycle, El, Gradient, TextStyle, row, text};

use super::super::Theme;
use super::{SHIMMER_SECS, should_animate};

/// Number of stationary gradient bands cross-faded across the loop.
const BANDS: usize = 4;
/// Half-width of each highlight band in normalized `0.0..=1.0` text-width coordinates.
const BAND_HALF: f32 = 0.35;
const CYCLE_STOPS: &[(f32, f32)] = &[
    (0.0, 0.0),
    (1.0 / BANDS as f32, 1.0),
    (2.0 / BANDS as f32, 0.0),
    (1.0, 0.0),
];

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

fn band_gradient(hi: Color, center: f32) -> Gradient {
    let transparent = hi.alpha(0.0);
    let left = (center - BAND_HALF).clamp(0.0, 1.0);
    let right = (center + BAND_HALF).clamp(0.0, 1.0);
    let mut stops = [(0.0, transparent); 4];
    let mut len = 0;
    if left > 0.0 {
        stops[len] = (0.0, transparent);
        len += 1;
    }
    if left < center {
        stops[len] = (left, transparent);
        len += 1;
    }
    stops[len] = (center, hi);
    len += 1;
    if right > center {
        stops[len] = (right, transparent);
        len += 1;
    }
    Gradient::linear(FRAC_PI_2, &stops[..len])
}

/// Renders text with a highlight band sweeping right-to-left **only inside the glyphs**.
///
/// Stationary copies with fixed horizontal [`Gradient`] peaks are cross-faded in sequence via
/// [`Cycle`], so no glyph ever translates or re-snaps relative to the base text.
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
    let mut overlay = row()
        .key(format!("{}-hi", spec.key))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden();
    for i in 0..BANDS {
        // Sweep right-to-left: band 0 peaks on the right (1.0), band BANDS-1 on the left (0.0).
        let center = 1.0 - (i as f32 / (BANDS - 1) as f32);
        let grad = band_gradient(hi_color, center);
        let cycle = Cycle {
            period: SHIMMER_SECS as f32,
            phase: i as f32 / BANDS as f32,
            stops: CYCLE_STOPS,
            still: 0.0,
            fps: Cycle::DISPLAY_RATE,
        };
        overlay = overlay.child(
            text(words.to_owned())
                .key(format!("{}-b{i}", spec.key))
                .font(spec.font)
                .truncate()
                .text_gradient(grad)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .a11y_hidden()
                .cycle(cycle),
        );
    }
    row()
        .key(spec.key)
        .self_start()
        .min_w(0.0)
        .max_w_full()
        .shrink_by(1.0)
        .child(base)
        .child(overlay)
}
