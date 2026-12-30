//! The ring with the context percentage, as a header button.

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Color, El, LineCap, Path, Shape, canvas_with, col, row, text};

use super::{Data, State, data};
use crate::model::sidebar::model_info::format_tokens;
use crate::model::telemetry::{ContextView, Level};
use crate::ui::kit::{self, Theme, Tone, icons, radius, size};

pub fn level_color(theme: &Theme, level: Level, ok: Color) -> Color {
    match level {
        Level::Ok => ok,
        Level::Warn => theme.shades(Tone::Warn).ink,
        Level::Over => theme.danger,
    }
}

/// A circular context meter with a tick where auto-compaction starts.
fn ring(theme: &Theme, view: &ContextView, size: f32, reach: f32) -> El {
    let track = theme.border;
    let filled = level_color(theme, view.level, theme.accent);
    let tick_color = theme.fg.alpha(0.6);
    let ratio = view.ratio.min(1.0);
    let tick = view.threshold_ratio;
    canvas_with(move |[w, _], _| {
        let mid = w / 2.0;
        let r = mid - 2.0;
        let mut shape = Shape::new().stroke_path(
            &Path::arc([mid, mid], r, 0.0, TAU),
            2.5,
            LineCap::Round,
            track,
        );
        if ratio > 0.0 {
            let arc = Path::arc([mid, mid], r, -FRAC_PI_2, -FRAC_PI_2 + TAU * ratio);
            shape = shape.stroke_path(&arc, 2.5, LineCap::Round, filled);
        }
        if let Some(tick) = tick {
            let (sin, cos) = (tick * TAU - FRAC_PI_2).sin_cos();
            let at = |d: f32| [mid + cos * d, mid + sin * d];
            shape = shape.line(
                at(r - reach),
                at(r + reach),
                1.25,
                LineCap::Butt,
                tick_color,
            );
        }
        shape
    })
    .key("telemetry-ring")
    .size(size, size)
    .shrink_by(0.0)
}

fn label_of(data: &Data) -> String {
    let view = &data.view;
    let mut label = match (view.percent_label(), view.used) {
        (Some(percent), _) => format!("Context {percent} used"),
        (None, Some(used)) => format!("{} tokens, context window unknown", format_tokens(used)),
        (None, None) => "Context usage not reported yet".to_owned(),
    };
    match data.watchdog {
        Some(w) if w.enabled => {
            label.push_str(if w.running {
                ", watchdog running"
            } else {
                ", watchdog on"
            });
        }
        Some(w) if w.available => label.push_str(", watchdog off for this session"),
        _ => {}
    }
    format!("Session telemetry: {label}")
}

fn eye(theme: &Theme, data: &Data, size: f32) -> Option<El> {
    let watchdog = data.watchdog.filter(|w| w.enabled)?;
    let color = if watchdog.running {
        theme.accent
    } else {
        theme.faint
    };
    Some(icons::view(&icons::EYE, size, color).key("telemetry-eye"))
}

/// Phones get a 44 point square with the percentage inside the ring; wide windows a pill.
pub fn chip(s: &State, theme: &Theme, session_id: &str, compact: bool) -> El {
    let data = data(s, session_id);
    let view = &data.view;
    let words = |value: String, color: Color, weight: f32, points: f32| {
        text(value)
            .font(theme.text(points, weight))
            .color(color)
            .shrink_by(0.0)
    };
    let mut button = kit::focusable(row(), theme)
        .key("telemetry-chip")
        .shrink_by(0.0)
        .center_y()
        .role("button")
        .label(label_of(&data))
        .help("Session telemetry")
        .hover_fill(theme.raised)
        .checked(s.telemetry.is_open())
        .on_press(|s: &mut State| s.toggle_telemetry());
    if s.telemetry.is_open() {
        button = button.fill(theme.raised);
    }
    if compact {
        let inner = match view.used {
            Some(used) if !view.percent_known => {
                words(format_tokens(used), theme.muted, 500.0, size::MICRO)
            }
            _ => col()
                .size(30.0, 30.0)
                .child(ring(theme, view, 30.0, 1.25))
                .child(
                    row().absolute(0.0, 0.0).size(30.0, 30.0).center().child(
                        words(
                            view.percent().map_or("–".to_owned(), |p| p.to_string()),
                            level_color(theme, view.level, theme.muted),
                            600.0,
                            size::MICRO,
                        )
                        .key("telemetry-percent"),
                    ),
                ),
        };
        return button
            .size(44.0, 44.0)
            .justify_center()
            .radius(radius::L)
            .child(inner)
            .children(eye(theme, &data, 12.0).map(|e| e.pin(None, Some(2.0), Some(2.0), None)));
    }
    let pct = view
        .percent()
        .map(|p| format!("{p}%"))
        .or_else(|| view.used.is_none().then(|| "—".to_owned()));
    button = button.h(30.0).px(8.0).gap(6.0).radius(radius::PILL);
    if let Some(pct) = pct {
        button = button.child(ring(theme, view, 18.0, 2.5)).child(
            words(
                pct,
                level_color(theme, view.level, theme.muted),
                500.0,
                size::TINY,
            )
            .key("telemetry-percent"),
        );
    }
    if let Some(used) = view.used {
        button = button.child(words(format_tokens(used), theme.faint, 450.0, size::TINY));
    }
    if data.compacting {
        button = button.child(
            words("compacting".to_owned(), theme.accent, 500.0, size::TINY)
                .key("telemetry-compacting"),
        );
    }
    button.children(eye(theme, &data, 14.0))
}
