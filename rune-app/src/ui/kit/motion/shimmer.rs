//! Glyph-only text shimmer using stationary plain-glyph copies with per-grapheme colour spans.

use rune::{Align, Color, Cycle, El, Span, TextStyle, row, text};

use super::super::Theme;
use super::{SHIMMER_SECS, should_animate};

/// Number of stationary highlight copies spaced across `0.0..=1.0` of the text.
const BANDS: usize = 6;
/// Half-width of the highlight band in text-width units (matches web `.shimmer-text`).
const BAND_HALF: f32 = 0.25;
/// Web `.shimmer-text` moves `-0.25 W -> 1.25 W` (`1.5 W`) in `0.88 s` (`0.4` of the `2.2 s` loop).
const SWEEP_FRAC: f32 = 0.4;
const SWEEP_SPAN_W: f32 = 1.5;
/// Spacing between adjacent copies in loop-fraction units.
const STEP: f32 = (1.0 / (BANDS - 1) as f32) * (SWEEP_FRAC / SWEEP_SPAN_W);
/// Second sweep starts at `1.4667 s` (`2/3` of the `2.2 s` loop).
const SECOND_SWEEP: f32 = 2.0 / 3.0;

const CYCLE_STOPS: &[(f32, f32)] = &[
    (0.0, 1.0),
    (STEP * 0.25, 0.866),
    (STEP * 0.50, 0.707),
    (STEP * 0.75, 0.5),
    (STEP, 0.0),
    (SECOND_SWEEP - STEP, 0.0),
    (SECOND_SWEEP - STEP * 0.75, 0.5),
    (SECOND_SWEEP - STEP * 0.50, 0.707),
    (SECOND_SWEEP - STEP * 0.25, 0.866),
    (SECOND_SWEEP, 1.0),
    (SECOND_SWEEP + STEP * 0.25, 0.866),
    (SECOND_SWEEP + STEP * 0.50, 0.707),
    (SECOND_SWEEP + STEP * 0.75, 0.5),
    (SECOND_SWEEP + STEP, 0.0),
    (1.0 - STEP, 0.0),
    (1.0 - STEP * 0.75, 0.5),
    (1.0 - STEP * 0.50, 0.707),
    (1.0 - STEP * 0.25, 0.866),
    (1.0, 1.0),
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

fn is_joining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0100..=0xE01EF
    )
}

/// Splits `s` into `(start_byte, end_byte)` grapheme spans so combining marks, variation selectors,
/// skin-tone modifiers, and ZWJ emoji stay with their base character.
fn grapheme_ranges(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((start, first)) = chars.next() {
        let mut end = start + first.len_utf8();
        while let Some(&(next_i, next_ch)) = chars.peek() {
            if next_ch == '\u{200D}' {
                chars.next();
                end = next_i + next_ch.len_utf8();
                if let Some((j_i, j_ch)) = chars.next() {
                    end = j_i + j_ch.len_utf8();
                }
            } else if is_joining_mark(next_ch) {
                chars.next();
                end = next_i + next_ch.len_utf8();
            } else {
                break;
            }
        }
        out.push((start, end));
    }
    out
}

fn band_spans(ranges: &[(usize, usize)], hi: Color, center: f32) -> Vec<Span> {
    let n = ranges.len().max(1) as f32;
    let mut spans = Vec::new();
    for (idx, &(start, end)) in ranges.iter().enumerate() {
        let u = (idx as f32 + 0.5) / n;
        let dist = (u - center).abs() / BAND_HALF;
        if dist < 1.0 {
            let alpha = (1.0 - dist) * hi.a;
            if alpha > 0.01 {
                spans.push(Span::new(start, end).color(hi.alpha(alpha)));
            }
        }
    }
    spans
}

/// Renders text with a highlight band sweeping left-to-right **only inside the glyphs**.
///
/// Stationary plain-glyph copies with per-grapheme colour [`Span`]s are cross-faded in sequence
/// via [`Cycle`] (matching the web `.shimmer-text` two-sweep `2.2 s` rhythm), so every bright
/// glyph shares the exact same layout as the dim base and never translates or re-snaps.
pub fn shimmer(theme: &Theme, spec: Shimmer, words: &str) -> El {
    shimmer_text(theme, spec, words, false)
}

pub(super) fn shimmer_wrapped(theme: &Theme, spec: Shimmer, words: &str) -> El {
    shimmer_text(theme, spec, words, true)
}

fn shimmer_text(theme: &Theme, spec: Shimmer, words: &str, wrap: bool) -> El {
    let style_label = |label: El| {
        if wrap {
            label.wrap().align(Align::Center)
        } else {
            label.truncate()
        }
    };
    let animate = should_animate(spec.active, spec.reduced_motion);
    let base_color = if animate {
        spec.color.unwrap_or(theme.muted)
    } else if spec.reduced_motion {
        spec.color.unwrap_or(theme.fg)
    } else {
        spec.color.unwrap_or(theme.muted)
    };
    let base = style_label(
        text(words.to_owned())
            .key(format!("{}-base", spec.key))
            .font(spec.font)
            .color(base_color)
            .min_w(0.0)
            .shrink_by(1.0),
    );
    if !animate {
        return base;
    }
    let hi_color = spec.highlight.unwrap_or(theme.accent);
    let ranges = grapheme_ranges(words);
    let mut overlay = row()
        .key(format!("{}-hi", spec.key))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden();
    for i in 0..BANDS {
        // Sweep left-to-right: copy 0 peaks at c = 0.0, copy BANDS-1 at c = 1.0.
        let center = i as f32 / (BANDS - 1) as f32;
        let phase = (center + 0.25) * (SWEEP_FRAC / SWEEP_SPAN_W);
        let spans = band_spans(&ranges, hi_color, center);
        let cycle = Cycle {
            period: SHIMMER_SECS as f32,
            phase,
            stops: CYCLE_STOPS,
            still: 0.0,
            fps: Cycle::DISPLAY_RATE,
        };
        overlay = overlay.child(style_label(
            text(words.to_owned())
                .key(format!("{}-b{i}", spec.key))
                .font(spec.font)
                .color(hi_color.alpha(0.0))
                .spans(spans)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .a11y_hidden()
                .cycle(cycle),
        ));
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
