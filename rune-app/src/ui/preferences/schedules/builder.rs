//! The fields that say when a schedule runs, as the web's `ScheduleBuilder.tsx`, with the
//! daemon's preview of the next runs.

use rune::{El, col, row, text};

use super::editor::{
    ScheduleEditor, ScheduleMenu, editor_mut, parse_ymd, sync_and_preview, with_editor,
};
use crate::model::settings::schedule::{
    BuilderState, DAY_ORDER, DAY_SHORT, IntervalUnit, MAX_TIMES, ScheduleMode, next_time,
};
use crate::model::settings::zoned;
use crate::ui::State;
use crate::ui::kit::{
    self, Calendar, Look, Select, SelectOption, TextFieldCb, Theme, Tone, focusable, icons, radius,
    size, space,
};

const UNIT_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "minutes",
        label: "minutes",
    },
    SelectOption {
        value: "hours",
        label: "hours",
    },
    SelectOption {
        value: "days",
        label: "days",
    },
];

/// Weekdays in the web's order, Monday first.
const WEEKDAY_OPTS: &[SelectOption<'static>] = &[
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
    SelectOption {
        value: "0",
        label: "Sunday",
    },
];

const HOURS: [&str; 25] = [
    "00:00", "01:00", "02:00", "03:00", "04:00", "05:00", "06:00", "07:00", "08:00", "09:00",
    "10:00", "11:00", "12:00", "13:00", "14:00", "15:00", "16:00", "17:00", "18:00", "19:00",
    "20:00", "21:00", "22:00", "23:00", "24:00",
];

fn hour_options(from: usize, to: usize) -> Vec<SelectOption<'static>> {
    HOURS[from..=to]
        .iter()
        .map(|h| SelectOption { value: h, label: h })
        .collect()
}

fn label(theme: &Theme, words: &str) -> El {
    text(words.to_owned())
        .font(theme.text(size::SMALL, 500.0))
        .color(theme.fg)
}

fn hint(theme: &Theme, words: impl Into<String>) -> El {
    text(words.into())
        .font(theme.text(size::TINY, 400.0))
        .color(theme.muted)
        .wrap()
        .w_full()
}

fn field(theme: &Theme, words: &str, control: El) -> El {
    col()
        .gap(space::XS)
        .child(label(theme, words))
        .child(control)
}

/// A rounded toggle: a schedule type or a day.
fn chip(theme: &Theme, key: String, words: &str, role: &'static str, on: bool) -> El {
    focusable(row(), theme)
        .key(key)
        .h(30.0)
        .min_w(40.0)
        .px(space::M)
        .center()
        .radius(radius::PILL)
        .role(role)
        .label(if on {
            format!("{words}: on")
        } else {
            words.to_owned()
        })
        .fill(if on {
            theme.accent.alpha(0.16)
        } else {
            theme.fg.alpha(0.04)
        })
        .border(
            1.0,
            if on {
                theme.accent.alpha(0.6)
            } else {
                theme.hairline
            },
        )
        .hover_fill(theme.fg.alpha(0.08))
        .child(
            text(words.to_owned())
                .font(theme.text(size::SMALL, if on { 600.0 } else { 500.0 }))
                .color(if on { theme.accent } else { theme.muted }),
        )
}

fn toggle_menu(s: &mut State, menu: ScheduleMenu) {
    with_editor(s, |ed| {
        ed.menu = (ed.menu != Some(menu)).then_some(menu);
        ed.tz_query.clear();
    });
}

fn select(
    ed: &ScheduleEditor,
    theme: &Theme,
    key: &str,
    words: &str,
    options: &[SelectOption<'_>],
    current: &str,
    menu: ScheduleMenu,
) -> El {
    kit::select(
        theme,
        Select {
            key,
            label: words,
            options,
            current,
            open: ed.menu == Some(menu),
            disabled: ed.saving,
            error: false,
        },
        move |s: &mut State| toggle_menu(s, menu),
    )
}

#[allow(clippy::too_many_arguments)]
fn input(
    ed: &ScheduleEditor,
    theme: &Theme,
    key: &str,
    words: &str,
    value: &rune::TextEdit,
    placeholder: &str,
    width: f32,
    edit: impl for<'a> Fn(&'a mut State) -> &'a mut rune::TextEdit + 'static,
) -> El {
    col().w(width).child(kit::text_field_cb(
        theme,
        TextFieldCb {
            key,
            value,
            placeholder,
            label: words,
            mono: true,
            disabled: ed.saving,
            error: false,
            max_len: None,
        },
        edit,
        |s, _| sync_and_preview(s),
    ))
}

fn day_chips(theme: &Theme, key: &'static str, days: [bool; 7], interval: bool) -> El {
    let mut out = row().w_full().gap(space::XS).flex_wrap();
    for day in DAY_ORDER {
        out = out.child(
            chip(
                theme,
                format!("{key}-{day}"),
                DAY_SHORT[day],
                "checkbox",
                days[day],
            )
            .on_press(move |s: &mut State| {
                with_editor(s, |ed| {
                    let days = if interval {
                        &mut ed.builder.interval_days
                    } else {
                        &mut ed.builder.days
                    };
                    days[day] = !days[day];
                });
                sync_and_preview(s);
            }),
        );
    }
    out
}

fn interval_fields(ed: &ScheduleEditor, current: &BuilderState, theme: &Theme) -> El {
    let every = field(
        theme,
        "Every",
        row()
            .gap(space::S)
            .child(input(
                ed,
                theme,
                "sched-ed-every",
                "Every",
                &ed.every,
                "30",
                90.0,
                |s| &mut editor_mut(s).every,
            ))
            .child(select(
                ed,
                theme,
                "sched-ed-unit",
                "Interval unit",
                UNIT_OPTS,
                ed.builder.unit.label(),
                ScheduleMenu::Unit,
            )),
    )
    .child(hint(theme, "Minimum 5 minutes"));
    let mut window = col()
        .key("sched-ed-window-box")
        .w_full()
        .gap(space::S)
        .child(
            kit::checkbox_row(
                theme,
                "sched-ed-window",
                "Only during active hours",
                None,
                ed.builder.window_enabled,
                ed.saving,
                |s: &mut State| {
                    with_editor(s, |ed| {
                        ed.builder.window_enabled = !ed.builder.window_enabled;
                    });
                    sync_and_preview(s);
                },
            )
            .px(0.0),
        );
    if ed.builder.window_enabled {
        window = window.child(
            row()
                .key("sched-ed-hours")
                .gap(space::S)
                .center_y()
                .child(select(
                    ed,
                    theme,
                    "sched-ed-from",
                    "Active from hour",
                    &hour_options(0, 23),
                    HOURS[(ed.builder.window_start as usize).min(23)],
                    ScheduleMenu::WindowStart,
                ))
                .child(label(theme, "to"))
                .child(select(
                    ed,
                    theme,
                    "sched-ed-to",
                    "Active until hour",
                    &hour_options(1, 24),
                    HOURS[(ed.builder.window_end as usize).min(24)],
                    ScheduleMenu::WindowEnd,
                )),
        );
    }
    if let Some(summary) = current.window_summary() {
        window = window.child(hint(theme, summary).key("sched-ed-summary"));
    }
    col()
        .w_full()
        .gap(space::M)
        .child(every)
        .child(window)
        .child(field(
            theme,
            "On days",
            day_chips(theme, "sched-ed-iday", ed.builder.interval_days, true),
        ))
}

fn daily_fields(ed: &ScheduleEditor, theme: &Theme) -> El {
    let mut times = row().w_full().gap(space::S).flex_wrap().center_y();
    for (i, value) in ed.times.iter().enumerate() {
        let mut one = row()
            .key(format!("sched-ed-at-{i}"))
            .gap(space::XS)
            .center_y()
            .child(input(
                ed,
                theme,
                &format!("sched-ed-time-{i}"),
                &format!("Time {}", i + 1),
                value,
                "09:00",
                86.0,
                move |s| &mut editor_mut(s).times[i],
            ));
        if ed.times.len() > 1 {
            one = one.child(kit::icon_button(
                theme,
                &format!("sched-ed-time-remove-{i}"),
                &icons::CLOSE,
                "Remove time",
                move |s: &mut State| {
                    with_editor(s, |ed| {
                        if ed.times.len() > 1 && i < ed.times.len() {
                            ed.times.remove(i);
                        }
                    });
                    sync_and_preview(s);
                },
            ));
        }
        times = times.child(one);
    }
    if ed.times.len() < MAX_TIMES {
        times = times.child(kit::small_button(
            theme,
            "sched-ed-time-add",
            Some(&icons::PLUS),
            "Add time",
            Look::Quiet,
            |s: &mut State| {
                with_editor(s, |ed| {
                    let now: Vec<String> = ed.times.iter().map(|t| t.text.clone()).collect();
                    ed.times.push(rune::TextEdit::new(next_time(&now)));
                });
                sync_and_preview(s);
            },
        ));
    }
    col()
        .w_full()
        .gap(space::M)
        .child(field(theme, "At", times).child(hint(
            theme,
            "Several times must share the same minutes (cron limitation).",
        )))
        .child(field(
            theme,
            "On days",
            day_chips(theme, "sched-ed-day", ed.builder.days, false),
        ))
}

fn time_field(ed: &ScheduleEditor, theme: &Theme) -> El {
    field(
        theme,
        "At",
        input(
            ed,
            theme,
            "sched-ed-time",
            "Time",
            &ed.time,
            "09:00",
            100.0,
            |s| &mut editor_mut(s).time,
        ),
    )
}

fn once_fields(ed: &ScheduleEditor, theme: &Theme) -> El {
    let date = parse_ymd(&ed.once_date)
        .and_then(|(y, m, d)| chrono::NaiveDate::from_ymd_opt(y, m, d))
        .map_or_else(
            || "Pick a date".to_owned(),
            |d| d.format("%a, %-d %b %Y").to_string(),
        );
    let button = focusable(row(), theme)
        .key("sched-ed-date-btn")
        .h(38.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.045))
        .border(
            1.0,
            if ed.menu == Some(ScheduleMenu::Calendar) {
                theme.accent.alpha(0.65)
            } else {
                theme.border
            },
        )
        .hover_fill(theme.fg.alpha(0.07))
        .role("button")
        .label(format!("Date: {date}"))
        .on_press(|s: &mut State| toggle_menu(s, ScheduleMenu::Calendar))
        .child(icons::view(&icons::CALENDAR, 14.0, theme.muted))
        .child(text(date).font(theme.text(size::UI, 450.0)).color(theme.fg));
    col()
        .w_full()
        .gap(space::S)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .items_end()
                .flex_wrap()
                .child(field(theme, "Run on", button))
                .child(field(
                    theme,
                    "At",
                    input(
                        ed,
                        theme,
                        "sched-ed-once-time",
                        "Time",
                        &ed.once_time,
                        "09:00",
                        100.0,
                        |s| &mut editor_mut(s).once_time,
                    ),
                )),
        )
        .child(hint(
            theme,
            "In the time zone below. Runs a single time, then it is removed.",
        ))
}

fn zone_field(ed: &ScheduleEditor, theme: &Theme) -> El {
    let open = ed.menu == Some(ScheduleMenu::Zone);
    field(
        theme,
        "Time zone",
        focusable(row(), theme)
            .key("sched-ed-tz-btn")
            .w_full()
            .max_w(320.0)
            .h(36.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::L)
            .fill(theme.fg.alpha(0.045))
            .border(
                1.0,
                if open {
                    theme.accent.alpha(0.65)
                } else {
                    theme.border
                },
            )
            .hover_fill(theme.fg.alpha(0.07))
            .role("combobox")
            .label(format!("Time zone: {}", ed.builder.timezone))
            .on_press(|s: &mut State| toggle_menu(s, ScheduleMenu::Zone))
            .child(
                text(ed.builder.timezone.replace('_', " "))
                    .font(theme.text(size::UI, 450.0))
                    .color(theme.fg)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted)),
    )
    .w_full()
}

fn preview(ed: &ScheduleEditor, theme: &Theme) -> Option<El> {
    let card = col()
        .key("sched-ed-preview")
        .w_full()
        .px(space::M)
        .py(space::S + 2.0)
        .gap(space::XS)
        .radius(radius::L)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline);
    if let Some(error) = &ed.preview_error {
        return Some(card.child(hint(theme, format!("Preview unavailable: {error}"))));
    }
    let Some(preview) = &ed.preview else {
        return ed
            .preview_loading
            .then(|| card.child(hint(theme, "Checking schedule…")));
    };
    if !preview.valid {
        return Some(
            kit::notice(
                theme,
                "sched-ed-prev-err",
                Tone::Danger,
                preview
                    .error
                    .clone()
                    .unwrap_or_else(|| "This schedule is not valid".to_owned()),
            )
            .shrink_by(0.0),
        );
    }
    let zone = &ed.builder.timezone;
    let local = zoned::local_zone();
    let both = *zone != local;
    let mut card = card.child(
        row()
            .w_full()
            .gap(space::S)
            .center_y()
            .child(icons::view(&icons::CALENDAR, 14.0, theme.accent))
            .child(
                text(preview.description.clone().unwrap_or_default())
                    .font(theme.text(size::SMALL + 0.5, 550.0))
                    .color(theme.fg)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            ),
    );
    if preview.next_runs.is_empty() {
        return Some(card.child(hint(theme, "No upcoming runs.")));
    }
    let cell = |words: String, color| {
        text(words)
            .font(theme.text(size::SMALL, 400.0))
            .color(color)
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(0.0)
            .truncate()
    };
    if both {
        card = card.child(
            row()
                .w_full()
                .gap(space::M)
                .child(cell(zone.replace('_', " "), theme.faint))
                .child(cell(
                    format!("Your time ({})", local.replace('_', " ")),
                    theme.faint,
                )),
        );
    }
    for run in preview.next_runs.iter().take(5) {
        let mut line = row()
            .w_full()
            .gap(space::M)
            .child(cell(zoned::run_time(run, zone), theme.fg));
        if both {
            line = line.child(cell(zoned::run_time(run, &local), theme.muted));
        }
        card = card.child(line);
    }
    Some(card)
}

pub(super) fn builder_box(ed: &ScheduleEditor, current: &BuilderState, theme: &Theme) -> El {
    let mut modes = row().w_full().gap(space::XS).flex_wrap();
    for (i, &mode) in ScheduleMode::ALL.iter().enumerate() {
        modes = modes.child(
            chip(
                theme,
                format!("sched-ed-mode-{i}"),
                mode.label(),
                "radio",
                ed.builder.mode == mode,
            )
            .on_press(move |s: &mut State| {
                with_editor(s, |ed| ed.builder.mode = mode);
                sync_and_preview(s);
            }),
        );
    }
    let fields = match ed.builder.mode {
        ScheduleMode::Interval => interval_fields(ed, current, theme),
        ScheduleMode::Daily => daily_fields(ed, theme),
        ScheduleMode::Weekly => row()
            .w_full()
            .gap(space::M)
            .flex_wrap()
            .child(field(
                theme,
                "On",
                select(
                    ed,
                    theme,
                    "sched-ed-weekday",
                    "Weekday",
                    WEEKDAY_OPTS,
                    &ed.builder.weekday.to_string(),
                    ScheduleMenu::Weekday,
                ),
            ))
            .child(time_field(ed, theme)),
        ScheduleMode::Monthly => row()
            .w_full()
            .gap(space::M)
            .flex_wrap()
            .child(field(
                theme,
                "Day of month",
                input(
                    ed,
                    theme,
                    "sched-ed-dom",
                    "Day of month",
                    &ed.month_day,
                    "1",
                    100.0,
                    |s| &mut editor_mut(s).month_day,
                ),
            ))
            .child(time_field(ed, theme)),
        ScheduleMode::Once => once_fields(ed, theme),
        ScheduleMode::Cron => col()
            .w_full()
            .gap(space::XS)
            .child(label(theme, "Cron expression"))
            .child(input(
                ed,
                theme,
                "sched-ed-cron",
                "Cron expression",
                &ed.cron_expr,
                "0 9 * * 1-5",
                280.0,
                |s| &mut editor_mut(s).cron_expr,
            ))
            .child(hint(
                theme,
                "Five fields: minute hour day-of-month month day-of-week. 0 9 * * 1-5 runs at 09:00 on weekdays; */15 * * * * every 15 minutes.",
            )),
    };
    let mut out = col()
        .w_full()
        .shrink_by(0.0)
        .padding(space::M)
        .gap(space::M)
        .radius(radius::L)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .child(modes.key("sched-ed-modes"))
        .child(fields.key(format!("sched-ed-fields-{}", ed.builder.mode.label())))
        .child(zone_field(ed, theme).key("sched-ed-zone"));
    if let Err(error) = current.build() {
        out = out.child(
            text(error)
                .key("sched-ed-build-err")
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }
    if let Some(warning) = current.warning() {
        out = out.child(
            text(warning)
                .key("sched-ed-warning")
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.shades(Tone::Warn).ink)
                .wrap()
                .w_full(),
        );
    }
    out = out.children(preview(ed, theme));
    if ed.builder.mode == ScheduleMode::Interval
        && let Some(anchor) = &ed.builder.start_at
    {
        out = out.child(
            row()
                .key("sched-ed-anchor")
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    hint(
                        theme,
                        format!("Anchor: {}", crate::ui::time::date_time(anchor)),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(kit::small_button(
                    theme,
                    "sched-ed-anchor-clear",
                    None,
                    "Clear anchor",
                    Look::Quiet,
                    |s: &mut State| {
                        with_editor(s, |ed| ed.builder.start_at = None);
                        sync_and_preview(s);
                    },
                )),
        );
    }
    out
}

fn close_menu(s: &mut State) {
    with_editor(s, |ed| ed.menu = None);
}

fn pick(s: &mut State, change: impl FnOnce(&mut ScheduleEditor)) {
    with_editor(s, |ed| {
        change(ed);
        ed.menu = None;
    });
    sync_and_preview(s);
}

fn zone_menu(ed: &ScheduleEditor, theme: &Theme) -> El {
    let search = kit::text_field_cb(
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
        |s: &mut State| &mut editor_mut(s).tz_query,
        |_, _| {},
    );
    let mut list = col()
        .key("sched-ed-tz-list")
        .w_full()
        .gap(space::HAIR)
        .max_h(240.0)
        .min_h(0.0)
        .shrink_by(1.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    let found = zoned::search(&ed.tz_query.text);
    if found.is_empty() {
        list = list.child(hint(theme, "No time zone matches.").padding(space::S));
    }
    for zone in found.into_iter().take(80) {
        let active = zone == ed.builder.timezone;
        list = list.child(
            focusable(row(), theme)
                .key(format!("sched-ed-tz-opt-{zone}"))
                .w_full()
                .h(28.0)
                .shrink_by(0.0)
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
                .label(zone.to_owned())
                .on_press(move |s: &mut State| {
                    pick(s, |ed| ed.builder.timezone = zone.to_owned());
                })
                .child(
                    text(zone.replace('_', " "))
                        .font(theme.text(size::SMALL, if active { 600.0 } else { 400.0 }))
                        .color(if active { theme.fg } else { theme.muted })
                        .truncate(),
                ),
        );
    }
    col()
        .w_full()
        .min_h(0.0)
        .shrink_by(1.0)
        .padding(space::XS)
        .gap(space::XS)
        .child(search)
        .child(list)
}

fn calendar_menu(ed: &ScheduleEditor, theme: &Theme) -> El {
    kit::calendar(
        theme,
        Calendar {
            key: "sched-ed-cal",
            year: ed.cal_year,
            month: ed.cal_month,
            selected: parse_ymd(&ed.once_date),
        },
        |s: &mut State| {
            with_editor(s, |ed| {
                if ed.cal_month == 1 {
                    (ed.cal_month, ed.cal_year) = (12, ed.cal_year - 1);
                } else {
                    ed.cal_month -= 1;
                }
            });
        },
        |s: &mut State| {
            with_editor(s, |ed| {
                if ed.cal_month == 12 {
                    (ed.cal_month, ed.cal_year) = (1, ed.cal_year + 1);
                } else {
                    ed.cal_month += 1;
                }
            });
        },
        |s: &mut State, y, m, d| {
            pick(s, |ed| ed.once_date = format!("{y:04}-{m:02}-{d:02}"));
        },
    )
}

/// The open menu, floating under the control it belongs to.
pub(super) fn menu(ed: &ScheduleEditor, theme: &Theme) -> Option<El> {
    let out = match ed.menu? {
        ScheduleMenu::Unit => kit::select_menu(
            theme,
            "sched-ed-unit",
            UNIT_OPTS,
            ed.builder.unit.label(),
            140.0,
            |s: &mut State, i| {
                pick(s, |ed| ed.builder.unit = IntervalUnit::ALL[i.min(2)]);
            },
            close_menu,
        ),
        ScheduleMenu::Weekday => kit::select_menu(
            theme,
            "sched-ed-weekday",
            WEEKDAY_OPTS,
            &ed.builder.weekday.to_string(),
            160.0,
            |s: &mut State, i| pick(s, |ed| ed.builder.weekday = DAY_ORDER[i.min(6)]),
            close_menu,
        ),
        ScheduleMenu::WindowStart => kit::select_menu(
            theme,
            "sched-ed-from",
            &hour_options(0, 23),
            HOURS[(ed.builder.window_start as usize).min(23)],
            130.0,
            |s: &mut State, i| pick(s, |ed| ed.builder.window_start = i as u32),
            close_menu,
        ),
        ScheduleMenu::WindowEnd => kit::select_menu(
            theme,
            "sched-ed-to",
            &hour_options(1, 24),
            HOURS[(ed.builder.window_end as usize).min(24)],
            130.0,
            |s: &mut State, i| pick(s, |ed| ed.builder.window_end = i as u32 + 1),
            close_menu,
        ),
        ScheduleMenu::Zone => kit::dropdown(
            theme,
            "sched-ed-tz-menu",
            "sched-ed-tz-btn",
            300.0,
            close_menu,
            zone_menu(ed, theme),
        ),
        ScheduleMenu::Calendar => kit::dropdown(
            theme,
            "sched-ed-cal-menu",
            "sched-ed-date-btn",
            254.0,
            close_menu,
            calendar_menu(ed, theme),
        ),
    };
    Some(out)
}
