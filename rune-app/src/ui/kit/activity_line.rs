//! Quiet status line at the bottom of a running transcript (`ActivityLine.tsx`).

use std::f32::consts::FRAC_PI_2;

use rune::{Anim, Curve, El, IntoPressHandler, el, row, text};

use super::basics::focusable;
use super::format::format_duration;
use super::icons;
use super::motion::{EASE_OUT_SLIDE, Shimmer, pulse_dot, shimmer};
use super::theme::{Theme, radius};

/// Plain-data specification for [`activity_line`].
pub struct ActivityLine<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub detail: Option<&'a str>,
    pub elapsed_ms: Option<i64>,
    pub tokens: Option<u64>,
    /// Active lines pulse the working dot and shimmer muted→fg; quiet lines use a faint dot.
    pub active: bool,
    pub reduced_motion: bool,
    /// Renders the 14 px faint disclosure arrow after the text, turning 90° when `expanded`.
    pub expandable: bool,
    pub expanded: bool,
    /// Optional accessible name when clickable (defaults to the visible text).
    pub aria_label: Option<&'a str>,
    /// Touch-sized hit target (`min_h 32`).
    pub touch: bool,
}

fn format_tokens_short(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.0}k", n as f64 / 1_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Renders one quiet line saying what is happening right now:
/// 6 px dot, shimmering label (muted→fg, 13 px / 20 px line height), optional disclosure arrow,
/// optional tabular elapsed time and token count, 20 px space above, 8 px gaps.
pub fn activity_line<M>(
    theme: &Theme,
    spec: ActivityLine<'_>,
    on_press: Option<impl IntoPressHandler<M>>,
) -> El {
    let detail_part = spec.detail.filter(|d| !d.is_empty());
    let text_body = match detail_part {
        Some(d) if d.ends_with('…') => format!("{} · {d}", spec.label),
        Some(d) => format!("{} · {d}…", spec.label),
        None if spec.label.ends_with('…') => spec.label.to_owned(),
        None => format!("{}…", spec.label),
    };
    let dot_color = if spec.active {
        theme.working
    } else {
        theme.faint
    };
    let dot = pulse_dot(
        format!("{}-dot", spec.key),
        6.0,
        dot_color,
        spec.active,
        spec.reduced_motion,
    );
    let mut label_font = theme.text(13.0, 400.0);
    label_font.line_height = 20.0;
    let label = if spec.active {
        shimmer(
            theme,
            Shimmer {
                key: format!("{}-label", spec.key),
                font: label_font,
                color: Some(theme.muted),
                highlight: Some(theme.fg),
                active: true,
                reduced_motion: spec.reduced_motion,
            },
            &text_body,
        )
    } else {
        text(text_body.clone())
            .key(format!("{}-label", spec.key))
            .font(label_font)
            .color(theme.muted)
            .truncate()
            .min_w(0.0)
    };
    let mut meta_parts = Vec::new();
    if let Some(ms) = spec.elapsed_ms {
        meta_parts.push(format_duration(ms.max(0)));
    }
    if let Some(tok) = spec.tokens {
        meta_parts.push(format!("~{} tok", format_tokens_short(tok)));
    }
    let mut line = row()
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .max_w_full()
        .shrink_by(1.0)
        .child(dot)
        .child(label.min_w(0.0).shrink_by(1.0));
    if spec.expandable {
        let anim: Anim = if spec.reduced_motion {
            Anim::INSTANT
        } else {
            Curve::tween(0.15, EASE_OUT_SLIDE).into()
        };
        let chevron = icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.faint)
            .key(format!("{}-arrow", spec.key))
            .shrink_by(0.0)
            .rotate(if spec.expanded { FRAC_PI_2 } else { 0.0 })
            .rotate_motion(anim);
        line = line.child(chevron);
    }
    if !meta_parts.is_empty() {
        let meta = meta_parts.join(" · ");
        let mut meta_font = theme.text(13.0, 400.0);
        meta_font.line_height = 20.0;
        line = line.child(
            text(meta)
                .key(format!("{}-elapsed", spec.key))
                .font(meta_font)
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }

    let inner = match on_press {
        Some(handler) => {
            let mut btn = focusable(row(), theme)
                .key(spec.key.to_owned())
                .px(4.0)
                .ml(-4.0)
                .radius(radius::S)
                .center_y()
                .min_w(0.0)
                .max_w_full()
                .shrink_by(1.0)
                .hover_fill(theme.raised.alpha(0.6))
                .role("button")
                .label(spec.aria_label.unwrap_or(&text_body).to_owned())
                .on_press(handler)
                .child(line);
            if spec.touch {
                btn = btn.min_h(32.0);
            }
            btn
        }
        None => line.key(spec.key.to_owned()),
    };

    row()
        .key(format!("{}-wrap", spec.key))
        .w_full()
        .pt(20.0)
        .min_w(0.0)
        .child(inner)
        .child(el().grow(1.0).min_w(0.0))
}
