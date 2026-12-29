//! The Schedules page: list, toggle, run now, delete with confirmation, and the schedule editor
//! modal with live preview of the next runs.

use rune::{El, TextEdit, col, row, text};

use super::{OpenSession, ScheduleEditor};
use crate::model::overview::types::Automation;
use crate::model::settings::schedule::{
    BuilderState, IntervalUnit, SCHEDULE_NAME_MAX, ScheduleMode, schedule_detail,
};
use crate::model::settings::types::{AutomationInput, AutomationPatch, Command};
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{
    self, Confirm, Dialog, Look, Select, SelectOption, TextFieldCb, Theme, Tone, icons, radius,
    size, space,
};

const MODE_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "interval",
        label: "Interval",
    },
    SelectOption {
        value: "daily",
        label: "Daily",
    },
    SelectOption {
        value: "weekly",
        label: "Weekly",
    },
    SelectOption {
        value: "monthly",
        label: "Monthly",
    },
    SelectOption {
        value: "once",
        label: "Once",
    },
    SelectOption {
        value: "cron",
        label: "Custom cron",
    },
];

const UNIT_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "minutes",
        label: "Minutes",
    },
    SelectOption {
        value: "hours",
        label: "Hours",
    },
    SelectOption {
        value: "days",
        label: "Days",
    },
];

const WEEKDAY_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "0",
        label: "Sunday",
    },
    SelectOption {
        value: "1",
        label: "Monday",
    },
    SelectOption {
        value: "2",
        label: "Tuesday",
    },
    SelectOption {
        value: "3",
        label: "Wednesday",
    },
    SelectOption {
        value: "4",
        label: "Thursday",
    },
    SelectOption {
        value: "5",
        label: "Friday",
    },
    SelectOption {
        value: "6",
        label: "Saturday",
    },
];

const DAY_LABELS: &[&str] = &["S", "M", "T", "W", "T", "F", "S"];

fn new_editor(editing: Option<&Automation>) -> ScheduleEditor {
    let builder = editing
        .map(|a| BuilderState::from_schedule(&a.schedule))
        .unwrap_or_default();
    ScheduleEditor {
        editing_id: editing.map(|a| a.id.clone()),
        name: TextEdit::new(editing.map(|a| a.name.clone()).unwrap_or_default()),
        prompt: TextEdit::new(editing.map(|a| a.prompt.clone()).unwrap_or_default()),
        enabled: editing.is_none_or(|a| a.enabled),
        every: TextEdit::new(builder.every.clone()),
        time: TextEdit::new(builder.time.clone()),
        month_day: TextEdit::new(builder.month_day.clone()),
        once_at: TextEdit::new(builder.once_at.clone()),
        cron_expr: TextEdit::new(builder.cron_expr.clone()),
        timezone: TextEdit::new(builder.timezone.clone()),
        builder,
        mode_open: false,
        unit_open: false,
        weekday_open: false,
        submitted: false,
        saving: false,
        error: None,
        preview_seq: 0,
        preview_loading: false,
        preview: None,
        preview_error: None,
    }
}

fn sync_and_preview(s: &mut State) {
    let Some(ed) = s
        .preferences
        .session
        .as_mut()
        .unwrap()
        .schedules
        .editor
        .as_mut()
    else {
        return;
    };
    ed.builder.every = ed.every.text.clone();
    ed.builder.time = ed.time.text.clone();
    ed.builder.month_day = ed.month_day.text.clone();
    ed.builder.once_at = ed.once_at.text.clone();
    ed.builder.cron_expr = ed.cron_expr.text.clone();
    ed.builder.timezone = ed.timezone.text.clone();
    ed.error = None;
    if let Ok(schedule) = ed.builder.build() {
        ed.preview_seq += 1;
        let seq = ed.preview_seq;
        ed.preview_loading = true;
        ed.preview_error = None;
        s.preferences
            .send(Command::PreviewSchedule { seq, schedule });
    } else {
        ed.preview = None;
        ed.preview_loading = false;
    }
}

fn save_editor(s: &mut State) {
    let Some(bot_id) = s.preferences.session.as_ref().map(|ses| ses.bot_id.clone()) else {
        return;
    };
    let project_id = s
        .bots
        .iter()
        .find(|b| b.id == bot_id)
        .map(|b| b.details.project_id.clone())
        .unwrap_or_default();
    let Some(ed) = s
        .preferences
        .session
        .as_mut()
        .unwrap()
        .schedules
        .editor
        .as_mut()
    else {
        return;
    };
    if ed.saving {
        return;
    }
    ed.submitted = true;
    ed.builder.every = ed.every.text.clone();
    ed.builder.time = ed.time.text.clone();
    ed.builder.month_day = ed.month_day.text.clone();
    ed.builder.once_at = ed.once_at.text.clone();
    ed.builder.cron_expr = ed.cron_expr.text.clone();
    ed.builder.timezone = ed.timezone.text.clone();
    let name = ed.name.text.trim().to_owned();
    let prompt = ed.prompt.text.trim().to_owned();
    if name.is_empty() || prompt.is_empty() {
        return;
    }
    let Ok(schedule) = ed.builder.build() else {
        return;
    };
    ed.saving = true;
    ed.error = None;
    let cmd = if let Some(id) = ed.editing_id.clone() {
        Command::UpdateSchedule {
            bot_id,
            id,
            patch: AutomationPatch {
                name: Some(name),
                prompt: Some(prompt),
                schedule: Some(schedule),
                enabled: Some(ed.enabled),
            },
        }
    } else {
        Command::CreateSchedule {
            bot_id: bot_id.clone(),
            input: AutomationInput {
                name,
                project_id,
                prompt,
                schedule,
                enabled: ed.enabled,
                target_bot_id: bot_id,
            },
        }
    };
    s.preferences.send(cmd);
}

pub fn view(ses: &OpenSession, bot: &Bot, theme: &Theme) -> El {
    let sc = &ses.schedules;
    let add_btn = kit::small_button(
        theme,
        "prefs-sched-add",
        Some(&icons::PLUS),
        "Add schedule",
        Look::Accent,
        |s: &mut State| {
            s.preferences.session.as_mut().unwrap().schedules.editor = Some(new_editor(None));
            sync_and_preview(s);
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
        return out.child(kit::notice(
            theme,
            "prefs-sched-loading",
            Tone::Neutral,
            "Loading schedules…",
        ));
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
        let busy = sc.busy_id.as_deref() == Some(item.id.as_str());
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
                    s.preferences.session.as_mut().unwrap().schedules.busy_id =
                        Some(toggle_id.clone());
                    s.preferences.send(Command::UpdateSchedule {
                        bot_id: bot_id.clone(),
                        id: toggle_id.clone(),
                        patch: AutomationPatch {
                            enabled: Some(next_enabled),
                            ..Default::default()
                        },
                    });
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
                        s.preferences.session.as_mut().unwrap().schedules.editor =
                            Some(new_editor(Some(&edit_item)));
                        sync_and_preview(s);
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
                        s.preferences.session.as_mut().unwrap().schedules.busy_id =
                            Some(run_id.clone());
                        s.preferences.send(Command::RunSchedule {
                            bot_id: run_bot.clone(),
                            id: run_id.clone(),
                        });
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
                        s.preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .schedules
                            .deleting_id = Some(del_id.clone());
                    },
                )
                .disabled(busy),
            );

        let mut meta = row().w_full().gap(space::S).flex_wrap().center_y();
        if !item.schedule_description.is_empty() {
            meta = meta.child(
                text(item.schedule_description.clone())
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.fg),
            );
        }
        meta = meta.child(kit::chip(theme, &schedule_detail(&item.schedule)));
        if let Some(next) = &item.next_run_at {
            meta = meta.child(
                text(format!("Next: {next}"))
                    .font(theme.text(size::SMALL - 0.5, 400.0))
                    .color(theme.faint),
            );
        }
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

/// Optional overlay dialogs owned by the Schedules page (editor modal and delete confirmation).
pub fn overlays(ses: &OpenSession, theme: &Theme) -> Option<El> {
    if let Some(del_id) = &ses.schedules.deleting_id {
        let name = ses
            .schedules
            .items
            .iter()
            .find(|a| &a.id == del_id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "this schedule".to_owned());
        let id = del_id.clone();
        let bot_id = ses.bot_id.clone();
        return Some(kit::confirm(
            theme,
            Confirm {
                key: "prefs-sched-confirm-del",
                title: "Delete schedule",
                message: format!("Permanently delete \"{name}\"? This cannot be undone."),
                confirm: "Delete",
                busy: ses.schedules.busy_id.is_some(),
                error: None,
            },
            |s: &mut State| {
                s.preferences
                    .session
                    .as_mut()
                    .unwrap()
                    .schedules
                    .deleting_id = None
            },
            move |s: &mut State| {
                s.preferences.session.as_mut().unwrap().schedules.busy_id = Some(id.clone());
                s.preferences.send(Command::DeleteSchedule {
                    bot_id: bot_id.clone(),
                    id: id.clone(),
                });
            },
        ));
    }
    let ed = ses.schedules.editor.as_ref()?;
    let title = if ed.editing_id.is_some() {
        "Edit schedule"
    } else {
        "New schedule"
    };
    let name_err =
        (ed.submitted && ed.name.text.trim().is_empty()).then_some("Give the schedule a name.");
    let prompt_err = (ed.submitted && ed.prompt.text.trim().is_empty())
        .then_some("Write the prompt to send to the bot.");
    let build_err = ed.builder.build().err();

    let mut body = col()
        .w_full()
        .px(space::L)
        .pb(space::M)
        .gap(space::M)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .min_h(0.0);
    if let Some(err) = &ed.error {
        body = body.child(kit::notice(
            theme,
            "sched-ed-error",
            Tone::Danger,
            err.clone(),
        ));
    }
    body = body
        .child(
            row()
                .w_full()
                .gap(space::M)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(space::XS)
                        .child(
                            text("Name")
                                .font(theme.text(size::SMALL, 500.0))
                                .color(theme.fg),
                        )
                        .child(kit::text_field_cb(
                            theme,
                            TextFieldCb {
                                key: "sched-ed-name",
                                value: &ed.name,
                                placeholder: "Morning status check",
                                label: "Name",
                                mono: false,
                                disabled: ed.saving,
                                error: name_err.is_some(),
                                max_len: Some(SCHEDULE_NAME_MAX),
                            },
                            |s: &mut State| {
                                &mut s
                                    .preferences
                                    .session
                                    .as_mut()
                                    .unwrap()
                                    .schedules
                                    .editor
                                    .as_mut()
                                    .unwrap()
                                    .name
                            },
                            |_, _| {},
                        ))
                        .children(name_err.map(|e| {
                            text(e)
                                .font(theme.text(size::TINY, 450.0))
                                .color(theme.danger)
                        })),
                )
                .child(
                    row()
                        .h(38.0)
                        .px(space::M)
                        .gap(space::S)
                        .center_y()
                        .radius(radius::L)
                        .fill(theme.fg.alpha(0.03))
                        .border(1.0, theme.hairline)
                        .child(
                            text("Enabled")
                                .font(theme.text(size::SMALL, 500.0))
                                .color(theme.fg),
                        )
                        .child(kit::switch(
                            theme,
                            "sched-ed-enabled",
                            "Enabled",
                            ed.enabled,
                            ed.saving,
                            |s: &mut State| {
                                if let Some(ed) = s
                                    .preferences
                                    .session
                                    .as_mut()
                                    .unwrap()
                                    .schedules
                                    .editor
                                    .as_mut()
                                {
                                    ed.enabled = !ed.enabled;
                                }
                            },
                        )),
                ),
        )
        .child(builder_box(ed, build_err.as_deref(), theme))
        .child(
            col()
                .w_full()
                .gap(space::XS)
                .child(
                    text("Prompt")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                )
                .child(
                    row()
                        .w_full()
                        .px(space::M)
                        .py(space::S)
                        .radius(radius::L)
                        .fill(theme.fg.alpha(0.04))
                        .border(
                            1.0,
                            if prompt_err.is_some() {
                                theme.danger.alpha(0.75)
                            } else {
                                theme.border
                            },
                        )
                        .child(
                            rune::text_input(&ed.prompt, theme.mono(size::SMALL + 0.5))
                                .key("sched-ed-prompt")
                                .placeholder(" Write the prompt to send on every run…", theme.faint)
                                .color(theme.fg)
                                .caret_color(theme.accent)
                                .label("Prompt")
                                .w_full()
                                .min_h(100.0)
                                .max_h(180.0)
                                .on_edit(|s: &mut State| {
                                    &mut s
                                        .preferences
                                        .session
                                        .as_mut()
                                        .unwrap()
                                        .schedules
                                        .editor
                                        .as_mut()
                                        .unwrap()
                                        .prompt
                                }),
                        ),
                )
                .children(prompt_err.map(|e| {
                    text(e)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.danger)
                })),
        );

    let save_label = if ed.saving {
        "Saving…"
    } else if ed.editing_id.is_some() {
        "Save changes"
    } else {
        "Create schedule"
    };
    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            kit::small_button(
                theme,
                "sched-ed-cancel",
                None,
                "Cancel",
                Look::Quiet,
                |s: &mut State| s.preferences.session.as_mut().unwrap().schedules.editor = None,
            )
            .h(32.0)
            .disabled(ed.saving),
        )
        .child(
            kit::small_button(
                theme,
                "sched-ed-save",
                None,
                save_label,
                Look::Accent,
                save_editor,
            )
            .h(32.0)
            .disabled(ed.saving || build_err.is_some())
            .opacity(if ed.saving || build_err.is_some() {
                0.5
            } else {
                1.0
            }),
        );

    Some(kit::dialog(
        theme,
        Dialog {
            key: "sched-ed",
            title,
            subtitle: Some("Configure when this bot runs and the exact prompt it receives.".into()),
            width: 620.0,
            body,
            footer: Some(footer),
        },
        |s: &mut State| s.preferences.session.as_mut().unwrap().schedules.editor = None,
    ))
}

fn builder_box(ed: &ScheduleEditor, build_err: Option<&str>, theme: &Theme) -> El {
    let mut box_el = col()
        .w_full()
        .padding(space::M)
        .gap(space::M)
        .radius(radius::L)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .child(
            row()
                .w_full()
                .gap(space::M)
                .items_start()
                .child(kit::select(
                    theme,
                    Select {
                        key: "sched-ed-mode",
                        label: "Schedule mode",
                        options: MODE_OPTS,
                        current: ed.builder.mode.key(),
                        open: ed.mode_open,
                        disabled: ed.saving,
                        error: false,
                    },
                    |s: &mut State| {
                        if let Some(ed) = s
                            .preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .schedules
                            .editor
                            .as_mut()
                        {
                            ed.mode_open = !ed.mode_open;
                        }
                    },
                    |s: &mut State, idx| {
                        if let Some(ed) = s
                            .preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .schedules
                            .editor
                            .as_mut()
                        {
                            ed.builder.mode =
                                ScheduleMode::ALL[idx.min(ScheduleMode::ALL.len() - 1)];
                            ed.mode_open = false;
                        }
                        sync_and_preview(s);
                    },
                ))
                .child(col().grow(1.0).min_w(0.0).child(kit::text_field_cb(
                    theme,
                    TextFieldCb {
                        key: "sched-ed-tz",
                        value: &ed.timezone,
                        placeholder: "UTC",
                        label: "Timezone",
                        mono: true,
                        disabled: ed.saving,
                        error: false,
                        max_len: None,
                    },
                    |s: &mut State| {
                        &mut s
                            .preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .schedules
                            .editor
                            .as_mut()
                            .unwrap()
                            .timezone
                    },
                    |s, _| sync_and_preview(s),
                ))),
        );

    match ed.builder.mode {
        ScheduleMode::Interval => {
            box_el = box_el.child(
                row()
                    .w_full()
                    .gap(space::S)
                    .items_start()
                    .child(col().w(100.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "sched-ed-every",
                            value: &ed.every,
                            placeholder: "30",
                            label: "Every",
                            mono: false,
                            disabled: ed.saving,
                            error: false,
                            max_len: Some(4),
                        },
                        |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                                .unwrap()
                                .every
                        },
                        |s, _| sync_and_preview(s),
                    )))
                    .child(kit::select(
                        theme,
                        Select {
                            key: "sched-ed-unit",
                            label: "Unit",
                            options: UNIT_OPTS,
                            current: ed.builder.unit.key(),
                            open: ed.unit_open,
                            disabled: ed.saving,
                            error: false,
                        },
                        |s: &mut State| {
                            if let Some(ed) = s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                            {
                                ed.unit_open = !ed.unit_open;
                            }
                        },
                        |s: &mut State, idx| {
                            if let Some(ed) = s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                            {
                                ed.builder.unit =
                                    IntervalUnit::ALL[idx.min(IntervalUnit::ALL.len() - 1)];
                                ed.unit_open = false;
                            }
                            sync_and_preview(s);
                        },
                    )),
            );
        }
        ScheduleMode::Daily => {
            let mut days_row = row().gap(space::XS).center_y();
            for (i, label) in DAY_LABELS.iter().enumerate() {
                let on = ed.builder.days[i];
                days_row = days_row.child(
                    kit::focusable(row(), theme)
                        .key(format!("sched-ed-day-{i}"))
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .fill(if on {
                            theme.accent
                        } else {
                            theme.fg.alpha(0.05)
                        })
                        .border(1.0, if on { theme.accent } else { theme.hairline })
                        .role("checkbox")
                        .label(format!("Day {label}"))
                        .on_press(move |s: &mut State| {
                            if let Some(ed) = s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                            {
                                ed.builder.days[i] = !ed.builder.days[i];
                            }
                            sync_and_preview(s);
                        })
                        .child(
                            text(*label)
                                .font(theme.text(size::TINY, 600.0))
                                .color(if on { theme.accent_fg } else { theme.muted }),
                        ),
                );
            }
            box_el = box_el.child(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .child(col().w(110.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "sched-ed-time",
                            value: &ed.time,
                            placeholder: "09:00",
                            label: "Time",
                            mono: true,
                            disabled: ed.saving,
                            error: false,
                            max_len: Some(5),
                        },
                        |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                                .unwrap()
                                .time
                        },
                        |s, _| sync_and_preview(s),
                    )))
                    .child(days_row),
            );
        }
        ScheduleMode::Weekly => {
            box_el = box_el.child(
                row()
                    .w_full()
                    .gap(space::M)
                    .items_start()
                    .child(kit::select(
                        theme,
                        Select {
                            key: "sched-ed-weekday",
                            label: "Weekday",
                            options: WEEKDAY_OPTS,
                            current: &ed.builder.weekday.to_string(),
                            open: ed.weekday_open,
                            disabled: ed.saving,
                            error: false,
                        },
                        |s: &mut State| {
                            if let Some(ed) = s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                            {
                                ed.weekday_open = !ed.weekday_open;
                            }
                        },
                        |s: &mut State, idx| {
                            if let Some(ed) = s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                            {
                                ed.builder.weekday = idx.min(6);
                                ed.weekday_open = false;
                            }
                            sync_and_preview(s);
                        },
                    ))
                    .child(col().w(110.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "sched-ed-time",
                            value: &ed.time,
                            placeholder: "09:00",
                            label: "Time",
                            mono: true,
                            disabled: ed.saving,
                            error: false,
                            max_len: Some(5),
                        },
                        |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                                .unwrap()
                                .time
                        },
                        |s, _| sync_and_preview(s),
                    ))),
            );
        }
        ScheduleMode::Monthly => {
            box_el = box_el.child(
                row()
                    .w_full()
                    .gap(space::M)
                    .child(col().w(90.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "sched-ed-dom",
                            value: &ed.month_day,
                            placeholder: "1",
                            label: "Day",
                            mono: false,
                            disabled: ed.saving,
                            error: false,
                            max_len: Some(2),
                        },
                        |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                                .unwrap()
                                .month_day
                        },
                        |s, _| sync_and_preview(s),
                    )))
                    .child(col().w(110.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "sched-ed-time",
                            value: &ed.time,
                            placeholder: "09:00",
                            label: "Time",
                            mono: true,
                            disabled: ed.saving,
                            error: false,
                            max_len: Some(5),
                        },
                        |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .schedules
                                .editor
                                .as_mut()
                                .unwrap()
                                .time
                        },
                        |s, _| sync_and_preview(s),
                    ))),
            );
        }
        ScheduleMode::Once => {
            box_el = box_el.child(kit::text_field_cb(
                theme,
                TextFieldCb {
                    key: "sched-ed-once",
                    value: &ed.once_at,
                    placeholder: "2026-05-01T09:00:00Z",
                    label: "Run at (RFC 3339)",
                    mono: true,
                    disabled: ed.saving,
                    error: false,
                    max_len: None,
                },
                |s: &mut State| {
                    &mut s
                        .preferences
                        .session
                        .as_mut()
                        .unwrap()
                        .schedules
                        .editor
                        .as_mut()
                        .unwrap()
                        .once_at
                },
                |s, _| sync_and_preview(s),
            ));
        }
        ScheduleMode::Cron => {
            box_el = box_el.child(kit::text_field_cb(
                theme,
                TextFieldCb {
                    key: "sched-ed-cron",
                    value: &ed.cron_expr,
                    placeholder: "0 9 * * 1-5",
                    label: "Cron expression",
                    mono: true,
                    disabled: ed.saving,
                    error: false,
                    max_len: None,
                },
                |s: &mut State| {
                    &mut s
                        .preferences
                        .session
                        .as_mut()
                        .unwrap()
                        .schedules
                        .editor
                        .as_mut()
                        .unwrap()
                        .cron_expr
                },
                |s, _| sync_and_preview(s),
            ));
        }
    }

    if let Some(err) = build_err {
        box_el = box_el.child(kit::notice(theme, "sched-ed-build-err", Tone::Danger, err));
    } else if ed.preview_loading {
        box_el = box_el.child(
            text("Checking next runs…")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    } else if let Some(preview) = &ed.preview {
        if let Some(err) = &preview.error {
            box_el = box_el.child(kit::notice(
                theme,
                "sched-ed-prev-err",
                Tone::Danger,
                err.clone(),
            ));
        } else {
            let mut prev = col().w_full().gap(space::HAIR);
            if let Some(desc) = &preview.description {
                prev = prev.child(
                    text(desc.clone())
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                );
            }
            for run in preview.next_runs.iter().take(4) {
                prev = prev.child(
                    text(format!("• {run}"))
                        .font(theme.mono(size::TINY))
                        .color(theme.muted),
                );
            }
            box_el = box_el.child(prev);
        }
    }
    box_el
}
