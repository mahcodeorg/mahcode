//! The Schedules page: list, toggle, run now, delete with confirmation, and editor overlays.

pub mod builder;
mod editor;
pub mod menus;
pub mod ttl;

use rune::{El, col, row, text};

use super::OpenSession;
use crate::model::settings::schedule::{readable_description, schedule_detail};
use crate::model::settings::types::{AutomationPatch, Command};
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Confirm, Look, Theme, Tone, icons, radius, size, space};
use crate::ui::time;

pub use builder::{ScheduleFields, ScheduleMenu, ScheduleTarget, builder_box};
pub(in crate::ui) use editor::open as open_editor;
pub use editor::{ScheduleEditor, overlays};
pub use menus::menu as builder_menu;
pub use ttl::{TtlFieldState, ttl_field, ttl_menu};

pub fn view(ses: &OpenSession, bot: &Bot, theme: &Theme) -> El {
    let sc = &ses.schedules;
    let add_btn = kit::small_button(
        theme,
        "prefs-sched-add",
        Some(&icons::PLUS),
        "Add schedule",
        Look::Accent,
        |s: &mut State| {
            editor::open(s, None);
        },
    )
    .h(32.0);
    let head = row()
        .w_full()
        .gap(space::M)
        .items_start()
        .child(col().grow(1.0).min_w(0.0).child(kit::section_header(
            theme,
            "Schedules",
            Some("Recurring prompts and one-off runs triggered automatically for this bot."),
        )))
        .child(add_btn);

    let mut out = col().w_full().gap(space::L).child(head);
    if let Some(err) = &sc.error {
        out = out.child(kit::notice(
            theme,
            "prefs-sched-error",
            Tone::Danger,
            err.clone(),
        ));
    }

    if sc.loading && !sc.loaded {
        return out.child(
            kit::loading_line(
                theme,
                "prefs-sched-loading",
                "Loading schedules…",
                !theme.avatar_motion,
            )
            .py(space::S),
        );
    }
    if sc.items.is_empty() {
        return out.child(
            col()
                .w_full()
                .py(space::XXL)
                .px(space::XL)
                .gap(space::S)
                .center()
                .radius(radius::XL)
                .fill(theme.fg.alpha(0.028))
                .border(1.0, theme.hairline)
                .child(icons::view(&icons::CALENDAR, 22.0, theme.success))
                .child(
                    text("No schedules yet")
                        .font(theme.text(size::BODY, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text("Automatically prompt this bot on a recurring interval, cron schedule, or one-time date.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .max_w(360.0)
                        .align(rune::Align::Center),
                ),
        );
    }

    let mut list = col().w_full().gap(space::M);
    for item in &sc.items {
        let busy = sc.busy.contains(&item.id);
        let bot_id = bot.id.clone();
        let toggle_id = item.id.clone();
        let edit_item = item.clone();
        let run_id = item.id.clone();
        let del_id = item.id.clone();
        let next_enabled = !item.enabled;
        let run_bot = bot.id.clone();

        let top = row()
            .w_full()
            .gap(space::S + 2.0)
            .center_y()
            .child(kit::switch(
                theme,
                &format!("prefs-sched-toggle-{}", item.id),
                &item.name,
                item.enabled,
                busy,
                move |s: &mut State| {
                    let command = Command::UpdateSchedule {
                        bot_id: bot_id.clone(),
                        id: toggle_id.clone(),
                        patch: AutomationPatch {
                            enabled: Some(next_enabled),
                            ..Default::default()
                        },
                    };
                    start(s, &toggle_id, command);
                },
            ))
            .child(
                text(item.name.clone())
                    .font(theme.text(size::CARD, 600.0))
                    .color(theme.fg)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                kit::icon_button(
                    theme,
                    &format!("prefs-sched-edit-{}", item.id),
                    &icons::PENCIL,
                    "Edit schedule",
                    move |s: &mut State| {
                        editor::open(s, Some(&edit_item));
                    },
                )
                .disabled(busy),
            )
            .child(
                kit::icon_button(
                    theme,
                    &format!("prefs-sched-run-{}", item.id),
                    &icons::PLAY,
                    "Run now",
                    move |s: &mut State| {
                        let command = Command::RunSchedule {
                            bot_id: run_bot.clone(),
                            id: run_id.clone(),
                        };
                        start(s, &run_id, command);
                    },
                )
                .disabled(busy),
            )
            .child(
                kit::icon_button(
                    theme,
                    &format!("prefs-sched-del-{}", item.id),
                    &icons::TRASH,
                    "Delete schedule",
                    move |s: &mut State| {
                        if let Some(ses) = s.preferences.session.as_mut() {
                            ses.schedules.deleting_id = Some(del_id.clone());
                        }
                    },
                )
                .disabled(busy),
            );

        let mut meta = row().w_full().gap(space::S).flex_wrap().center_y();
        if !item.schedule_description.is_empty() {
            meta = meta.child(
                text(readable_description(
                    &item.schedule_description,
                    time::date_time,
                ))
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg)
                .wrap()
                .w_full()
                .min_w(0.0),
            );
        }
        meta = meta.child(kit::chip(
            theme,
            &schedule_detail(&item.schedule, time::date_time),
        ));
        let next = item
            .next_run_at
            .as_deref()
            .map_or_else(|| "unscheduled".to_owned(), time::date_time);
        meta = meta.child(
            text(format!("Next: {next}"))
                .font(theme.text(size::SMALL - 0.5, 400.0))
                .color(theme.faint),
        );
        if let Some(run) = &item.last_run {
            let tone = match run.status.as_str() {
                "succeeded" => Tone::Success,
                "failed" => Tone::Danger,
                "running" => Tone::Accent,
                _ => Tone::Neutral,
            };
            meta = meta.child(kit::status(theme, tone, &format!("last {}", run.status)));
        }

        let mut card = col()
            .key(format!("prefs-sched-card-{}", item.id))
            .w_full()
            .padding(space::L)
            .gap(space::S)
            .radius(radius::XL)
            .fill(theme.fg.alpha(0.028))
            .border(1.0, theme.hairline)
            .child(top)
            .child(meta);
        if !item.prompt.is_empty() {
            card = card.child(
                row()
                    .w_full()
                    .px(space::M)
                    .py(space::S)
                    .radius(radius::M)
                    .fill(theme.fg.alpha(0.035))
                    .border(1.0, theme.hairline)
                    .child(
                        text(item.prompt.clone())
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .max_lines(3)
                            .w_full(),
                    ),
            );
        }
        list = list.child(card);
    }
    out.child(list)
}

/// One request per schedule at a time.
fn start(s: &mut State, id: &str, command: Command) {
    let Some(ses) = s.preferences.session.as_mut() else {
        return;
    };
    if ses.schedules.busy.iter().any(|busy| busy == id) {
        return;
    }
    ses.schedules.busy.push(id.to_owned());
    s.preferences.send(command);
}

pub fn delete_confirm(ses: &OpenSession, del_id: &str, theme: &Theme) -> El {
    let name = ses
        .schedules
        .items
        .iter()
        .find(|a| a.id == del_id)
        .map(|a| a.name.clone())
        .unwrap_or_else(|| "this schedule".to_owned());
    let id = del_id.to_owned();
    let bot_id = ses.bot_id.clone();
    kit::confirm(
        theme,
        Confirm {
            key: "prefs-sched-confirm-del",
            title: "Delete schedule",
            message: format!("Permanently delete \"{name}\"? This cannot be undone."),
            confirm: "Delete",
            busy: ses.schedules.busy.iter().any(|busy| busy == del_id),
            error: None,
        },
        |s: &mut State| {
            if let Some(ses) = s.preferences.session.as_mut() {
                ses.schedules.deleting_id = None;
            }
        },
        move |s: &mut State| {
            let command = Command::DeleteSchedule {
                bot_id: bot_id.clone(),
                id: id.clone(),
            };
            start(s, &id, command);
        },
    )
}
