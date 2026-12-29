//! A compact, keyboard-accessible month calendar for picking a date. Plain data and callbacks.

use rune::{El, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable, icon_button, icons};

const WEEKDAYS: &[&str] = &["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MONTHS: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Monday-based weekday index (`0 = Mon ..= 6 = Sun`) for the 1st of `(year, month)`.
pub fn first_weekday_monday(year: i32, month: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = month.clamp(1, 12) as usize;
    let y = if m < 3 { year - 1 } else { year };
    let dow_sun = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + 1).rem_euclid(7) as usize;
    (dow_sun + 6) % 7
}

pub struct Calendar {
    pub key: &'static str,
    pub year: i32,
    /// 1-indexed (`1..=12`).
    pub month: u32,
    pub selected: Option<(i32, u32, u32)>,
}

pub fn calendar<S: 'static>(
    theme: &Theme,
    spec: Calendar,
    on_prev: impl Fn(&mut S) + 'static,
    on_next: impl Fn(&mut S) + 'static,
    on_pick: impl Fn(&mut S, i32, u32, u32) + Clone + 'static,
) -> El {
    let month_name = MONTHS
        .get(spec.month.clamp(1, 12) as usize - 1)
        .copied()
        .unwrap_or("Month");
    let header = row()
        .w_full()
        .pb(space::XS)
        .center_y()
        .child(icon_button(
            theme,
            &format!("{}-prev", spec.key),
            &icons::BACK,
            "Previous month",
            on_prev,
        ))
        .child(
            text(format!("{month_name} {}", spec.year))
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.fg)
                .grow(1.0)
                .align(rune::Align::Center),
        )
        .child(icon_button(
            theme,
            &format!("{}-next", spec.key),
            &icons::CHEVRON_RIGHT,
            "Next month",
            on_next,
        ));

    let mut week_head = row().w_full().gap(space::HAIR);
    for wd in WEEKDAYS {
        week_head = week_head.child(
            text(*wd)
                .font(theme.text(size::TINY, 550.0))
                .color(theme.faint)
                .w(32.0)
                .align(rune::Align::Center),
        );
    }

    let offset = first_weekday_monday(spec.year, spec.month);
    let total = days_in_month(spec.year, spec.month);
    let mut grid = col().w_full().gap(space::HAIR);
    let mut day = 1u32;
    let mut slot = 0usize;
    while day <= total {
        let mut r = row().gap(space::HAIR);
        for _ in 0..7 {
            if slot < offset || day > total {
                r = r.child(el().size(32.0, 28.0));
            } else {
                let d = day;
                let picked = spec.selected == Some((spec.year, spec.month, d));
                let pick = on_pick.clone();
                let (y, m) = (spec.year, spec.month);
                r = r.child(
                    focusable(row(), theme)
                        .key(format!("{}-day-{d}", spec.key))
                        .size(32.0, 28.0)
                        .radius(radius::S)
                        .center()
                        .role("button")
                        .label(format!("{y}-{m:02}-{d:02}"))
                        .fill(if picked {
                            theme.accent
                        } else {
                            theme.fg.alpha(0.0)
                        })
                        .hover_fill(if picked {
                            theme.accent
                        } else {
                            theme.fg.alpha(0.08)
                        })
                        .on_press(move |s: &mut S| pick(s, y, m, d))
                        .child(
                            text(d.to_string())
                                .font(theme.text(size::SMALL, if picked { 600.0 } else { 450.0 }))
                                .color(if picked { theme.accent_fg } else { theme.fg }),
                        ),
                );
                day += 1;
            }
            slot += 1;
        }
        grid = grid.child(r);
    }

    col()
        .key(spec.key.to_owned())
        .padding(space::S)
        .gap(space::XS)
        .radius(radius::L)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .child(header)
        .child(week_head)
        .child(grid)
}
