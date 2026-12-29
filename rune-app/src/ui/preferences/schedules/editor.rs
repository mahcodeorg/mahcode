//! Schedule editor modal dialog: name, enabled switch, builder box, prompt, and actions.

use rune::{El, TextEdit, col, row, text};

use super::builder;
use crate::model::overview::types::Automation;
use crate::model::settings::schedule::{BuilderState, SCHEDULE_NAME_MAX};
use crate::model::settings::types::{AutomationInput, AutomationPatch, Command};
use crate::ui::State;
use crate::ui::kit::{self, Dialog, Look, TextFieldCb, Theme, Tone, radius, size, space};
use crate::ui::preferences::{OpenSession, ScheduleEditor};

pub(super) fn parse_ymd(s: &str) -> (i32, u32, u32) {
    let date = s.split('T').next().unwrap_or(s);
    let mut parts = date.split('-');
    let y = parts.next().and_then(|p| p.parse().ok()).unwrap_or(2026);
    let m = parts
        .next()
        .and_then(|p| p.parse().ok())
        .filter(|m: &u32| (1..=12).contains(m))
        .unwrap_or(1);
    let d = parts
        .next()
        .and_then(|p| p.parse().ok())
        .filter(|d: &u32| (1..=31).contains(d))
        .unwrap_or(1);
    (y, m, d)
}

pub(super) fn new_editor(editing: Option<&Automation>) -> ScheduleEditor {
    let builder = editing
        .map(|a| BuilderState::from_schedule(&a.schedule))
        .unwrap_or_default();
    let (cal_year, cal_month, _) = parse_ymd(&builder.once_at);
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
        tz_query: TextEdit::default(),
        builder,
        mode_open: false,
        unit_open: false,
        weekday_open: false,
        tz_open: false,
        cal_open: false,
        cal_year,
        cal_month,
        submitted: false,
        saving: false,
        error: None,
        preview_seq: 0,
        preview_loading: false,
        preview: None,
        preview_error: None,
    }
}

pub(super) fn sync_and_preview(s: &mut State) {
    let Some(ses) = s.preferences.session.as_mut() else {
        return;
    };
    let Some(ed) = ses.schedules.editor.as_mut() else {
        return;
    };
    ed.builder.every = ed.every.text.clone();
    ed.builder.time = ed.time.text.clone();
    ed.builder.month_day = ed.month_day.text.clone();
    ed.builder.once_at = ed.once_at.text.clone();
    ed.builder.cron_expr = ed.cron_expr.text.clone();
    ed.builder.timezone = ed.timezone.text.clone();
    ed.error = None;
    let built = ed.builder.build();
    if let Ok(schedule) = built {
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
        .and_then(|ses| ses.schedules.editor.as_mut())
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

pub fn overlays(ses: &OpenSession, theme: &Theme) -> Option<El> {
    if let Some(del_id) = &ses.schedules.deleting_id {
        return Some(super::delete_confirm(ses, del_id, theme));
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
                                    .and_then(|ses| ses.schedules.editor.as_mut())
                                {
                                    ed.enabled = !ed.enabled;
                                }
                            },
                        )),
                ),
        )
        .child(builder::builder_box(ed, build_err.as_deref(), theme))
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
                |s: &mut State| {
                    if let Some(ses) = s.preferences.session.as_mut() {
                        ses.schedules.editor = None;
                    }
                },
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
        |s: &mut State| {
            if let Some(ses) = s.preferences.session.as_mut() {
                ses.schedules.editor = None;
            }
        },
    ))
}
