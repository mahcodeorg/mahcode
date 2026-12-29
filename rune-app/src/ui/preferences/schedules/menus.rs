//! Floating menus for the shared schedule builder (unit, weekday, hours, timezone, calendar).

use rune::{El, col, row, text};

use super::builder::{
    HOURS, ScheduleFields, ScheduleMenu, ScheduleTarget, UNIT_OPTS, WEEKDAY_OPTS, fields_mut, hint,
    hour_options, parse_ymd, with_fields,
};
use crate::model::settings::schedule::{DAY_ORDER, IntervalUnit};
use crate::model::settings::zoned;
use crate::ui::State;
use crate::ui::kit::{self, Calendar, TextFieldCb, Theme, focusable, radius, size, space};

fn close_menu(s: &mut State, target: ScheduleTarget) {
    with_fields(s, target, |ed| ed.menu = None);
}

fn pick(s: &mut State, target: ScheduleTarget, change: impl FnOnce(&mut ScheduleFields)) {
    with_fields(s, target, |ed| {
        change(ed);
        ed.menu = None;
    });
    (target.sync_and_preview)(s);
}

fn zone_menu(ed: &ScheduleFields, theme: &Theme, target: ScheduleTarget) -> El {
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
        move |s: &mut State| &mut fields_mut(s, target).tz_query,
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
                    pick(s, target, |ed| ed.builder.timezone = zone.to_owned());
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

fn calendar_menu(ed: &ScheduleFields, theme: &Theme, target: ScheduleTarget) -> El {
    kit::calendar(
        theme,
        Calendar {
            key: "sched-ed-cal",
            year: ed.cal_year,
            month: ed.cal_month,
            selected: parse_ymd(&ed.once_date),
        },
        move |s: &mut State| {
            with_fields(s, target, |ed| {
                if ed.cal_month == 1 {
                    (ed.cal_month, ed.cal_year) = (12, ed.cal_year - 1);
                } else {
                    ed.cal_month -= 1;
                }
            });
        },
        move |s: &mut State| {
            with_fields(s, target, |ed| {
                if ed.cal_month == 12 {
                    (ed.cal_month, ed.cal_year) = (1, ed.cal_year + 1);
                } else {
                    ed.cal_month += 1;
                }
            });
        },
        move |s: &mut State, y, m, d| {
            pick(s, target, |ed| {
                ed.once_date = format!("{y:04}-{m:02}-{d:02}")
            });
        },
    )
}

/// The open menu, floating under the control it belongs to.
pub fn menu(ed: &ScheduleFields, theme: &Theme, target: ScheduleTarget) -> Option<El> {
    let out = match ed.menu? {
        ScheduleMenu::Unit => kit::select_menu(
            theme,
            "sched-ed-unit",
            UNIT_OPTS,
            ed.builder.unit.label(),
            140.0,
            move |s: &mut State, i| {
                pick(s, target, |ed| {
                    ed.builder.unit = IntervalUnit::ALL[i.min(2)]
                });
            },
            move |s| close_menu(s, target),
        ),
        ScheduleMenu::Weekday => kit::select_menu(
            theme,
            "sched-ed-weekday",
            WEEKDAY_OPTS,
            &ed.builder.weekday.to_string(),
            160.0,
            move |s: &mut State, i| pick(s, target, |ed| ed.builder.weekday = DAY_ORDER[i.min(6)]),
            move |s| close_menu(s, target),
        ),
        ScheduleMenu::WindowStart => kit::select_menu(
            theme,
            "sched-ed-from",
            &hour_options(0, 23),
            HOURS[(ed.builder.window_start as usize).min(23)],
            130.0,
            move |s: &mut State, i| pick(s, target, |ed| ed.builder.window_start = i as u32),
            move |s| close_menu(s, target),
        ),
        ScheduleMenu::WindowEnd => kit::select_menu(
            theme,
            "sched-ed-to",
            &hour_options(1, 24),
            HOURS[(ed.builder.window_end as usize).min(24)],
            130.0,
            move |s: &mut State, i| pick(s, target, |ed| ed.builder.window_end = i as u32 + 1),
            move |s| close_menu(s, target),
        ),
        ScheduleMenu::Zone => kit::dropdown(
            theme,
            "sched-ed-tz-menu",
            "sched-ed-tz-btn",
            300.0,
            move |s| close_menu(s, target),
            zone_menu(ed, theme, target),
        ),
        ScheduleMenu::Calendar => kit::dropdown(
            theme,
            "sched-ed-cal-menu",
            "sched-ed-date-btn",
            254.0,
            move |s| close_menu(s, target),
            calendar_menu(ed, theme, target),
        ),
    };
    Some(out)
}
