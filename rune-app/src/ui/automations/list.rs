//! Automations list view: intro/empty state, stats row, project filter, and grouped list.

use rune::{Align, El, col, row, text};

use super::actions::{navigate, refresh};
use super::list_intro::{filter_chip, list_intro, stats_row};
use super::list_rows::automation_row;
use super::{AutomationRoute, LoadStatus, pane_header};
use crate::model::automations::{
    AutomationPhase, UPDATE_DAEMON_MESSAGE, automation_phase, automation_projects, automation_stats,
};
use crate::model::overview::types::Automation;
use crate::ui::State;
use crate::ui::kit::{self, Look, Theme, icons, radius, size, space};

const PAGE_MAX: f32 = 768.0;

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let page = &s.automations;
    let show_new = matches!(page.status, LoadStatus::Ready) && !page.items.is_empty();
    let new_btn = show_new.then(|| {
        kit::small_button(
            theme,
            "auto-new-btn",
            Some(&icons::PLUS),
            if narrow { "" } else { "New automation" },
            Look::Accent,
            |s: &mut State| navigate(s, AutomationRoute::New { from: None }),
        )
        .h(32.0)
        .label("New automation")
    });

    let header = pane_header(theme, "Automations", None, false, new_btn, PAGE_MAX, narrow);
    let body = match &page.status {
        LoadStatus::Unsupported => unsupported(theme),
        LoadStatus::Loading => kit::loading_pane(
            theme,
            "automations-loading",
            "Loading automations…",
            !theme.avatar_motion,
        ),
        LoadStatus::Error(err) => error_view(theme, err),
        LoadStatus::Ready if page.items.is_empty() => empty_view(theme, narrow),
        LoadStatus::Ready => ready_view(s, theme, narrow),
    };

    col()
        .key("auto-list-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(
            col().w_full().grow(1.0).min_h(0.0).child(
                col()
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body),
            ),
        )
}

fn column_wrap(narrow: bool, child: El) -> El {
    row().w_full().justify_center().child(
        col()
            .w_full()
            .max_w(PAGE_MAX)
            .px(if narrow { space::L } else { space::XL })
            .py(space::XL)
            .gap(space::L)
            .child(child),
    )
}

fn unsupported(theme: &Theme) -> El {
    col()
        .key("auto-unsupported")
        .w_full()
        .grow(1.0)
        .center()
        .px(space::XL)
        .py(space::XXL)
        .gap(space::M)
        .child(
            row()
                .size(44.0, 44.0)
                .center()
                .radius(radius::XL)
                .fill(theme.fg.alpha(0.05))
                .child(icons::view(&icons::CALENDAR, 20.0, theme.muted)),
        )
        .child(
            text(UPDATE_DAEMON_MESSAGE)
                .font(theme.text(size::BODY, 500.0))
                .color(theme.fg)
                .align(Align::Center),
        )
        .child(
            text("This mahcode daemon does not support scheduled runs yet. Update and restart it, then come back here.")
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted)
                .wrap()
                .max_w(400.0)
                .align(Align::Center),
        )
}

fn error_view(theme: &Theme, error: &str) -> El {
    let notice = col()
        .key("auto-load-error")
        .w_full()
        .max_w(440.0)
        .padding(space::L)
        .gap(space::S)
        .radius(radius::L)
        .fill(theme.danger.alpha(0.08))
        .border(1.0, theme.danger.alpha(0.3))
        .child(
            text(format!("Could not load automations: {error}"))
                .font(theme.text(size::UI, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        )
        .child(
            row().child(
                kit::small_button(
                    theme,
                    "auto-retry-btn",
                    Some(&icons::REFRESH),
                    "Retry",
                    Look::Quiet,
                    refresh,
                )
                .h(30.0),
            ),
        );
    row()
        .w_full()
        .justify_center()
        .pt(space::XXL)
        .px(space::L)
        .child(notice)
}

fn empty_view(theme: &Theme, narrow: bool) -> El {
    let example = col()
        .w_full()
        .max_w(440.0)
        .padding(space::M)
        .gap(space::XS)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(
            text("Morning triage · weekdays at 09:00")
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            text("“Summarize new GitHub issues and failing CI runs since yesterday.”")
                .font(theme.mono(size::SMALL))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );

    let card = col()
        .key("auto-empty")
        .w_full()
        .px(space::XL)
        .py(space::XXL)
        .gap(space::L)
        .center()
        .radius(radius::XL)
        .border(1.0, theme.border)
        .child(
            row()
                .size(44.0, 44.0)
                .center()
                .radius(radius::XL)
                .fill(theme.accent.alpha(0.12))
                .child(icons::view(&icons::CALENDAR, 20.0, theme.accent)),
        )
        .child(
            col()
                .gap(space::XS)
                .center()
                .child(
                    text("No automations yet")
                        .font(theme.text(size::BODY, 550.0))
                        .color(theme.fg),
                )
                .child(
                    text("Create one to run a prompt on a schedule, for example:")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .align(Align::Center),
                ),
        )
        .child(example)
        .child(
            kit::small_button(
                theme,
                "auto-empty-new-btn",
                Some(&icons::PLUS),
                "New automation",
                Look::Accent,
                |s: &mut State| navigate(s, AutomationRoute::New { from: None }),
            )
            .h(38.0)
            .px(space::L),
        );

    column_wrap(
        narrow,
        col()
            .w_full()
            .gap(space::L)
            .child(list_intro(theme, 0, true, narrow))
            .child(card),
    )
}

fn ready_view(s: &State, theme: &Theme, narrow: bool) -> El {
    let page = &s.automations;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let count = page.items.len();
    let expanded = page.intro_choice.unwrap_or(false);

    let mut content = col()
        .w_full()
        .gap(space::L)
        .child(list_intro(theme, count, expanded, narrow));

    let stats = automation_stats(&page.items, now_ms);
    let mut controls = col()
        .w_full()
        .gap(space::S)
        .child(stats_row(theme, &stats, now_ms));

    let projects = automation_projects(&page.items);
    if projects.len() > 1 {
        let mut filter_row = row()
            .key("auto-project-filter")
            .w_full()
            .gap(space::XS)
            .flex_wrap();
        filter_row = filter_row.child(
            filter_chip(
                theme,
                "auto-filter-all".into(),
                "All projects",
                page.project_filter.is_none(),
            )
            .on_press(|s: &mut State| s.automations.project_filter = None),
        );
        for (pid, pname) in projects {
            let selected = page.project_filter.as_deref() == Some(&pid);
            let pid_click = pid.clone();
            filter_row = filter_row.child(
                filter_chip(theme, format!("auto-filter-{pid}"), &pname, selected).on_press(
                    move |s: &mut State| {
                        s.automations.project_filter = Some(pid_click.clone());
                    },
                ),
            );
        }
        controls = controls.child(filter_row);
    }
    content = content.child(controls);

    let shown: Vec<&Automation> = match &page.project_filter {
        Some(pid) => page.items.iter().filter(|a| &a.project_id == pid).collect(),
        None => page.items.iter().collect(),
    };

    let mut groups_col = col().w_full().gap(space::XL);
    for phase in [
        AutomationPhase::Active,
        AutomationPhase::Paused,
        AutomationPhase::Completed,
    ] {
        let group_items: Vec<&Automation> = shown
            .iter()
            .copied()
            .filter(|a| automation_phase(a) == phase)
            .collect();
        if group_items.is_empty() {
            continue;
        }
        let heading = row()
            .w_full()
            .px(space::XS)
            .gap(space::S)
            .center_y()
            .child(
                text(phase.title().to_uppercase())
                    .font(theme.text(size::TINY, 600.0))
                    .color(theme.faint),
            )
            .child(
                text(group_items.len().to_string())
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.faint),
            );

        let mut list_card = col()
            .w_full()
            .radius(radius::XL)
            .fill(theme.panel)
            .border(1.0, theme.hairline);
        for (idx, automation) in group_items.iter().enumerate() {
            if idx > 0 {
                list_card = list_card.child(kit::rule(theme));
            }
            list_card = list_card.child(automation_row(s, automation, phase, now_ms, theme));
        }

        groups_col = groups_col.child(
            col()
                .key(format!("auto-group-{}", phase.title()))
                .w_full()
                .gap(space::S)
                .child(heading)
                .child(list_card),
        );
    }

    content = content.child(groups_col);
    column_wrap(narrow, content)
}
