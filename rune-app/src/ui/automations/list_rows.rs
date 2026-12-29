//! Row rendering and shared project chip for the Automations list.

use rune::{El, col, row, text};

use super::actions::{navigate, open_session, toggle};
use super::{AutomationRoute, menu_button};
use crate::model::automations::{
    AutomationPhase, last_run_text, run_status_label, schedule_status_text,
};
use crate::model::overview::types::Automation;
use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, focusable, icons, radius, size, space};

pub(super) fn automation_row(
    s: &State,
    automation: &Automation,
    phase: AutomationPhase,
    now_ms: i64,
    theme: &Theme,
) -> El {
    let id = automation.id.clone();
    let busy = s.automations.busy.contains(&id);
    let active = phase == AutomationPhase::Active;
    let icon_badge = row()
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::M)
        .fill(if active {
            theme.accent.alpha(0.12)
        } else {
            theme.fg.alpha(0.05)
        })
        .child(icons::view(
            &icons::CALENDAR,
            15.0,
            if active { theme.accent } else { theme.faint },
        ));

    let (pill_label, pill_tone) = match phase {
        AutomationPhase::Active => ("Active", Tone::Accent),
        AutomationPhase::Paused => ("Paused", Tone::Neutral),
        AutomationPhase::Completed => ("Completed", Tone::Success),
    };
    let title_line = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(
            text(automation.name.clone())
                .font(theme.text(size::CARD, 550.0))
                .color(theme.fg)
                .min_w(0.0)
                .truncate(),
        )
        .child(kit::status(theme, pill_tone, pill_label));

    let mut sub_line = row().w_full().gap(space::S).flex_wrap().center_y();
    if !automation.project_name.is_empty() {
        sub_line = sub_line.child(project_chip(theme, &automation.project_name));
    }
    if !automation.schedule_description.is_empty() {
        sub_line = sub_line.child(
            text(automation.schedule_description.clone())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .min_w(0.0),
        );
    }

    let mut meta_line = row().w_full().gap(space::M).flex_wrap().center_y().child(
        text(schedule_status_text(automation, now_ms))
            .font(theme.text(size::TINY, 400.0))
            .color(if active { theme.muted } else { theme.faint }),
    );
    if let Some(run) = &automation.last_run {
        let last_text = if phase == AutomationPhase::Completed {
            Some(run_status_label(&run.status).to_owned())
        } else {
            last_run_text(automation, now_ms)
        };
        if let Some(txt) = last_text {
            let dot_color = match run.status.as_str() {
                "succeeded" => theme.success,
                "failed" => theme.danger,
                "running" => theme.accent,
                _ => theme.faint,
            };
            let content = row()
                .gap(space::XS)
                .center_y()
                .child(kit::dot(dot_color, 6.0))
                .child(
                    text(txt)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.faint),
                );
            if let Some(sid) = run.session_id.clone() {
                meta_line = meta_line.child(
                    focusable(row(), theme)
                        .key(format!("auto-last-run-{}", automation.id))
                        .px(space::XS)
                        .radius(radius::S)
                        .hover_fill(theme.fg.alpha(0.06))
                        .role("button")
                        .label("Open this run’s session")
                        .on_press(move |st: &mut State| open_session(st, sid.clone()))
                        .child(content),
                );
            } else {
                meta_line = meta_line.child(content);
            }
        }
    }

    let open_id = id.clone();
    let main_area = focusable(row(), theme)
        .key(format!("auto-row-open-{}", automation.id))
        .grow(1.0)
        .min_w(0.0)
        .gap(space::M)
        .items_start()
        .radius(radius::M)
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label(automation.name.clone())
        .on_press(move |st: &mut State| {
            navigate(
                st,
                AutomationRoute::Detail {
                    id: open_id.clone(),
                },
            );
        })
        .child(icon_badge)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(title_line)
                .child(sub_line)
                .child(meta_line),
        );

    let toggle_id = id.clone();
    let next_enabled = !automation.enabled;
    let controls = row()
        .shrink_by(0.0)
        .gap(space::XS)
        .center_y()
        .child(kit::switch(
            theme,
            &format!("auto-toggle-{}", automation.id),
            "Enabled",
            automation.enabled,
            busy,
            move |st: &mut State| toggle(st, toggle_id.clone(), next_enabled),
        ))
        .child(menu_button(theme, automation));

    row()
        .key(format!("auto-row-{}", automation.id))
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::M)
        .items_start()
        .child(main_area)
        .child(controls)
}

pub(super) fn project_chip(theme: &Theme, name: &str) -> El {
    row()
        .h(22.0)
        .px(space::XS + 2.0)
        .gap(space::XS)
        .center_y()
        .radius(radius::S)
        .fill(theme.fg.alpha(0.05))
        .child(icons::view(&icons::FOLDER, 12.0, theme.muted))
        .child(
            text(name.to_owned())
                .font(theme.text(size::TINY, 500.0))
                .color(theme.muted)
                .truncate(),
        )
}
