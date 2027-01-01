use rune::{Color, El, ScrollSpec, Shadow, Transition, col, el, row, text};

use super::super::rows::{family_slug, gauge};
use crate::model::overview::types::Session;
use crate::model::sidebar::detail::{Fact, facts, grouped};
use crate::model::sidebar::model_info::{ContextGauge, GaugeLevel, model_family, short_model_name};
use crate::ui::{State, Theme, kit::radius};

impl Fact {
    fn view(self, theme: &Theme) -> El {
        let value = label(theme, self.value, 12.0, theme.fg);
        let hint = self.hint.map(|hint| label(theme, hint, 11.0, theme.faint));
        let values = if theme.font_scale > 1.0 && hint.is_some() {
            col()
                .gap(1.0)
                .child(row().w_full().justify_end().child(value))
                .children(hint.map(|hint| row().w_full().justify_end().child(hint)))
        } else {
            row().gap(6.0).justify_end().child(value).children(hint)
        };
        row()
            .w_full()
            .gap(12.0)
            .child(
                label(theme, self.label, 11.0, theme.muted)
                    .w(76.0 * theme.font_scale)
                    .shrink_by(0.0),
            )
            .child(values.grow(1.0).min_w(0.0))
    }
}

fn label(theme: &Theme, value: impl Into<String>, size: f32, ink: Color) -> El {
    text(value.into())
        .font(theme.text(size, 400.0))
        .color(ink)
        .min_w(0.0)
        .truncate()
}

fn context(theme: &Theme, gauge: ContextGauge, bar_width: f32) -> El {
    let (fill, ink) = match gauge.level {
        GaugeLevel::Ok => (theme.accent, theme.muted),
        GaugeLevel::Warn => (theme.warn, theme.working),
        GaugeLevel::Danger => (theme.danger, theme.danger),
    };
    let percent = gauge
        .percent
        .map_or_else(|| "—".to_owned(), |p| format!("{p}%"));
    let detail = match (
        gauge.used.map(grouped),
        gauge.window.map(grouped),
        gauge.percent,
    ) {
        (Some(used), Some(window), Some(p)) => format!("{p}% of {window} tokens ({used} used)"),
        (Some(used), Some(window), None) => format!("Over the {window} token window ({used} used)"),
        (Some(used), None, _) => format!("{used} tokens (window unknown)"),
        (None, Some(window), _) => format!("Unknown of {window} tokens"),
        (None, None, _) => "Unknown".to_owned(),
    };
    let bar = if let Some(ratio) = gauge.ratio {
        row()
            .w_full()
            .h(6.0)
            .radius(radius::PILL)
            .fill(theme.fg.alpha(0.10))
            .child(
                el().w((ratio * 100.0).round().max(6.0) * bar_width / 100.0)
                    .h_full()
                    .radius(radius::PILL)
                    .fill(fill),
            )
    } else {
        row().w_full().h(6.0).gap(2.0).children(
            (0..(bar_width / 4.0) as usize)
                .map(|_| el().size(2.0, 2.0).fill(theme.faint.alpha(0.5))),
        )
    };
    col()
        .w_full()
        .gap(6.0)
        .mt(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .child(label(theme, "Context", 11.0, theme.muted))
                .child(label(
                    theme,
                    percent,
                    11.0,
                    if gauge.used.is_none() {
                        theme.faint
                    } else {
                        ink
                    },
                )),
        )
        .child(bar)
        .child(label(theme, detail, 11.0, theme.muted))
}

fn pill(theme: &Theme, value: impl Into<String>, ink: Color, fill: Color) -> El {
    row()
        .min_w(0.0)
        .px(8.0)
        .py(1.0)
        .radius(radius::PILL)
        .fill(fill)
        .child(
            text(value.into())
                .min_w(0.0)
                .truncate()
                .font(theme.text(11.0, 500.0))
                .color(ink),
        )
}

pub(super) fn view(
    s: &State,
    theme: &Theme,
    session: &Session,
    now: i64,
    width: f32,
    max_h: f32,
) -> El {
    let title = session
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or("Untitled session");
    let (status, ink, fill) = match session.status.as_str() {
        "running" => ("Running", theme.accent, theme.accent.alpha(0.15)),
        "completed" => ("Completed", theme.success, theme.success.alpha(0.15)),
        "faulted" => ("Failed", theme.danger, theme.danger.alpha(0.15)),
        "idle" => ("Idle", theme.muted, theme.fg.alpha(0.08)),
        other => (other, theme.muted, theme.fg.alpha(0.08)),
    };
    let model = session.selected_model.as_deref();
    let model_chip = short_model_name(model).map(|name| {
        let ink = theme.model_color(family_slug(model_family(model)));
        pill(theme, name, ink, ink.alpha(0.14))
    });
    col()
        .key("session-detail-panel")
        .transition(Transition::none())
        .w(width)
        .max_h(max_h)
        .fill(theme.panel)
        .radius(radius::XL)
        .border(1.0, theme.border.alpha(0.60))
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .inert()
        .child(
            col()
                .w_full()
                .padding(14.0)
                .gap(6.0)
                .child(
                    text(title.to_owned())
                        .w_full()
                        .truncate()
                        .font(theme.text(13.0, 500.0))
                        .color(theme.fg),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(6.0)
                        .child(pill(theme, status, ink, fill).shrink_by(0.0))
                        .children(model_chip),
                )
                .child(context(
                    theme,
                    gauge(
                        &s.models,
                        session.context_tokens,
                        session.context_window,
                        model,
                    ),
                    (width - 30.0).max(0.0),
                ))
                .child(
                    col()
                        .w_full()
                        .mt(6.0)
                        .pt(12.0)
                        .gap(6.0)
                        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
                        .children(facts(session, now).into_iter().map(|fact| fact.view(theme))),
                ),
        )
}
