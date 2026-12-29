//! Schedule builder UI: mode picker, searchable timezone picker, mode-specific inputs
//! (including month calendar for Once), and live preview of the next runs.

use rune::{El, TextEdit, col, row, text};

use super::editor::{parse_ymd, sync_and_preview};
use crate::model::settings::schedule::{IntervalUnit, ScheduleMode};
use crate::ui::State;
use crate::ui::kit::{
    self, Calendar, Select, SelectOption, TextFieldCb, Theme, Tone, icons, radius, size, space,
};
use crate::ui::preferences::ScheduleEditor;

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

const COMMON_TIMEZONES: &[&str] = &[
    "UTC",
    "Europe/London",
    "Europe/Dublin",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Amsterdam",
    "Europe/Stockholm",
    "Europe/Helsinki",
    "Europe/Tallinn",
    "Europe/Riga",
    "Europe/Vilnius",
    "Europe/Warsaw",
    "Europe/Zurich",
    "Europe/Madrid",
    "Europe/Rome",
    "Europe/Athens",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "America/Toronto",
    "America/Sao_Paulo",
    "Asia/Tokyo",
    "Asia/Seoul",
    "Asia/Singapore",
    "Asia/Shanghai",
    "Asia/Kolkata",
    "Asia/Dubai",
    "Australia/Sydney",
    "Pacific/Auckland",
];

const DAY_LABELS: &[&str] = &["S", "M", "T", "W", "T", "F", "S"];

pub(super) fn builder_box(ed: &ScheduleEditor, build_err: Option<&str>, theme: &Theme) -> El {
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
                            .and_then(|ses| ses.schedules.editor.as_mut())
                        {
                            ed.mode_open = !ed.mode_open;
                        }
                    },
                    |s: &mut State, idx| {
                        if let Some(ed) = s
                            .preferences
                            .session
                            .as_mut()
                            .and_then(|ses| ses.schedules.editor.as_mut())
                        {
                            ed.builder.mode =
                                ScheduleMode::ALL[idx.min(ScheduleMode::ALL.len() - 1)];
                            ed.mode_open = false;
                        }
                        sync_and_preview(s);
                    },
                ))
                .child(timezone_picker(ed, theme)),
        );

    box_el = match ed.builder.mode {
        ScheduleMode::Interval => box_el.child(interval_row(ed, theme)),
        ScheduleMode::Daily => box_el.child(daily_row(ed, theme)),
        ScheduleMode::Weekly => box_el.child(weekly_row(ed, theme)),
        ScheduleMode::Monthly => box_el.child(monthly_row(ed, theme)),
        ScheduleMode::Once => box_el.child(once_row(ed, theme)),
        ScheduleMode::Cron => box_el.child(cron_row(ed, theme)),
    };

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

fn timezone_picker(ed: &ScheduleEditor, theme: &Theme) -> El {
    let cur = if ed.timezone.text.trim().is_empty() {
        "UTC"
    } else {
        ed.timezone.text.trim()
    };
    let mut wrap = col().grow(1.0).min_w(0.0).gap(space::XS).child(
        kit::focusable(row(), theme)
            .key("sched-ed-tz-btn")
            .w_full()
            .h(36.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::L)
            .fill(theme.fg.alpha(0.045))
            .border(
                1.0,
                if ed.tz_open {
                    theme.accent.alpha(0.65)
                } else {
                    theme.border
                },
            )
            .hover_fill(theme.fg.alpha(0.07))
            .role("combobox")
            .label(format!("Timezone: {cur}"))
            .on_press(|s: &mut State| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    ed.tz_open = !ed.tz_open;
                }
            })
            .child(
                text(cur.to_owned())
                    .font(theme.mono(size::SMALL))
                    .color(theme.fg)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icons::view(
                if ed.tz_open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                },
                13.0,
                theme.muted,
            )),
    );
    if ed.tz_open {
        let q = ed.tz_query.text.trim().to_ascii_lowercase();
        let matches: Vec<&str> = COMMON_TIMEZONES
            .iter()
            .copied()
            .filter(|tz| q.is_empty() || tz.to_ascii_lowercase().contains(&q))
            .take(8)
            .collect();
        let mut menu = col()
            .key("sched-ed-tz-menu")
            .w_full()
            .padding(space::XS)
            .gap(space::HAIR)
            .radius(radius::L)
            .fill(theme.canvas)
            .border(1.0, theme.border)
            .child(kit::text_field_cb(
                theme,
                TextFieldCb {
                    key: "sched-ed-tz-search",
                    value: &ed.tz_query,
                    placeholder: "Search timezone…",
                    label: "Search timezone",
                    mono: false,
                    disabled: false,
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
                        .tz_query
                },
                |_, _| {},
            ));
        for tz in matches {
            let active = tz == cur;
            let pick = tz.to_owned();
            menu = menu.child(
                kit::focusable(row(), theme)
                    .key(format!("sched-ed-tz-opt-{tz}"))
                    .w_full()
                    .h(28.0)
                    .px(space::S)
                    .center_y()
                    .radius(radius::S)
                    .fill(if active {
                        theme.accent.alpha(0.12)
                    } else {
                        theme.fg.alpha(0.0)
                    })
                    .hover_fill(theme.fg.alpha(0.05))
                    .role("option")
                    .label(tz.to_owned())
                    .on_press(move |s: &mut State| {
                        if let Some(ed) = s
                            .preferences
                            .session
                            .as_mut()
                            .and_then(|ses| ses.schedules.editor.as_mut())
                        {
                            ed.timezone = TextEdit::new(pick.clone());
                            ed.tz_query.clear();
                            ed.tz_open = false;
                        }
                        sync_and_preview(s);
                    })
                    .child(
                        text(tz)
                            .font(theme.mono(size::TINY))
                            .color(if active { theme.fg } else { theme.muted })
                            .truncate(),
                    ),
            );
        }
        wrap = wrap.child(menu);
    }
    wrap
}

fn time_field(ed: &ScheduleEditor, theme: &Theme) -> El {
    col().w(110.0).child(kit::text_field_cb(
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
    ))
}

fn interval_row(ed: &ScheduleEditor, theme: &Theme) -> El {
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
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    ed.unit_open = !ed.unit_open;
                }
            },
            |s: &mut State, idx| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    ed.builder.unit = IntervalUnit::ALL[idx.min(IntervalUnit::ALL.len() - 1)];
                    ed.unit_open = false;
                }
                sync_and_preview(s);
            },
        ))
}

fn daily_row(ed: &ScheduleEditor, theme: &Theme) -> El {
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
                        .and_then(|ses| ses.schedules.editor.as_mut())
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
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(time_field(ed, theme))
        .child(days_row)
}

fn weekly_row(ed: &ScheduleEditor, theme: &Theme) -> El {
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
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    ed.weekday_open = !ed.weekday_open;
                }
            },
            |s: &mut State, idx| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    ed.builder.weekday = idx.min(6);
                    ed.weekday_open = false;
                }
                sync_and_preview(s);
            },
        ))
        .child(time_field(ed, theme))
}

fn monthly_row(ed: &ScheduleEditor, theme: &Theme) -> El {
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
        .child(time_field(ed, theme))
}

fn once_row(ed: &ScheduleEditor, theme: &Theme) -> El {
    let selected = parse_ymd(&ed.once_at.text);
    let date_label = format!("{:04}-{:02}-{:02}", selected.0, selected.1, selected.2);
    let mut wrap = col().w_full().gap(space::S).child(
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(
                kit::focusable(row(), theme)
                    .key("sched-ed-date-btn")
                    .h(36.0)
                    .px(space::M)
                    .gap(space::S)
                    .center_y()
                    .radius(radius::L)
                    .fill(theme.fg.alpha(0.045))
                    .border(
                        1.0,
                        if ed.cal_open {
                            theme.accent.alpha(0.65)
                        } else {
                            theme.border
                        },
                    )
                    .hover_fill(theme.fg.alpha(0.07))
                    .role("button")
                    .label(format!("Date: {date_label}"))
                    .on_press(|s: &mut State| {
                        if let Some(ed) = s
                            .preferences
                            .session
                            .as_mut()
                            .and_then(|ses| ses.schedules.editor.as_mut())
                        {
                            ed.cal_open = !ed.cal_open;
                        }
                    })
                    .child(icons::view(&icons::CALENDAR, 14.0, theme.muted))
                    .child(
                        text(date_label)
                            .font(theme.mono(size::SMALL))
                            .color(theme.fg),
                    ),
            )
            .child(time_field(ed, theme)),
    );
    if ed.cal_open {
        wrap = wrap.child(kit::calendar(
            theme,
            Calendar {
                key: "sched-ed-cal",
                year: ed.cal_year,
                month: ed.cal_month,
                selected: Some(selected),
            },
            |s: &mut State| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    if ed.cal_month == 1 {
                        ed.cal_month = 12;
                        ed.cal_year -= 1;
                    } else {
                        ed.cal_month -= 1;
                    }
                }
            },
            |s: &mut State| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    if ed.cal_month == 12 {
                        ed.cal_month = 1;
                        ed.cal_year += 1;
                    } else {
                        ed.cal_month += 1;
                    }
                }
            },
            |s: &mut State, y, m, d| {
                if let Some(ed) = s
                    .preferences
                    .session
                    .as_mut()
                    .and_then(|ses| ses.schedules.editor.as_mut())
                {
                    let hhmm = if ed.time.text.trim().len() == 5 {
                        ed.time.text.trim().to_owned()
                    } else {
                        "09:00".to_owned()
                    };
                    ed.once_at = TextEdit::new(format!("{y:04}-{m:02}-{d:02}T{hhmm}:00Z"));
                    ed.cal_open = false;
                }
                sync_and_preview(s);
            },
        ));
    }
    wrap
}

fn cron_row(ed: &ScheduleEditor, theme: &Theme) -> El {
    kit::text_field_cb(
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
    )
}
