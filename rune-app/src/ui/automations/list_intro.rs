//! Intro banner, summary stat chips, and project filter chips for the Automations list.

use rune::{El, col, row, text};

use crate::model::automations::{AutomationStats, stat_chips};
use crate::ui::State;
use crate::ui::kit::{self, Theme, focusable, icons, radius, size, space};

const INTRO_SUBTITLE: &str =
    "Run prompts on a schedule. Each run starts a new session in its project with full tools.";

pub(super) fn stats_row(theme: &Theme, stats: &AutomationStats, now_ms: i64) -> El {
    let chips = stat_chips(stats, now_ms);
    let mut out = row().key("auto-stats").w_full().gap(space::XS).flex_wrap();
    for chip in chips {
        let mut pill = row()
            .h(24.0)
            .px(space::S)
            .gap(space::XS)
            .center_y()
            .radius(radius::M)
            .border(
                1.0,
                if chip.danger {
                    theme.danger.alpha(0.35)
                } else {
                    theme.hairline
                },
            );
        if chip.danger {
            pill = pill.fill(theme.danger.alpha(0.06));
        }
        let val_color = if chip.danger { theme.danger } else { theme.fg };
        let lbl_color = if chip.danger {
            theme.danger
        } else {
            theme.muted
        };
        let val_el = text(chip.value)
            .font(theme.text(size::SMALL, 550.0))
            .color(val_color);
        let lbl_el = text(chip.label)
            .font(theme.text(size::SMALL, 400.0))
            .color(lbl_color);
        pill = if chip.value_first {
            pill.child(val_el).child(lbl_el)
        } else {
            pill.child(lbl_el).child(val_el)
        };
        out = out.child(pill);
    }
    out
}

pub(super) fn filter_chip(theme: &Theme, key: String, label: &str, selected: bool) -> El {
    focusable(row(), theme)
        .key(key)
        .h(28.0)
        .px(space::M)
        .center()
        .radius(radius::PILL)
        .role("radio")
        .label(label.to_owned())
        .fill(if selected {
            theme.accent.alpha(0.16)
        } else {
            theme.fg.alpha(0.04)
        })
        .border(
            1.0,
            if selected {
                theme.accent.alpha(0.6)
            } else {
                theme.hairline
            },
        )
        .hover_fill(theme.fg.alpha(0.08))
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, if selected { 600.0 } else { 500.0 }))
                .color(if selected { theme.accent } else { theme.muted }),
        )
}

pub(super) fn list_intro(theme: &Theme, count: usize, open: bool, narrow: bool) -> El {
    let mut out = col().w_full().gap(space::S).child(
        text(INTRO_SUBTITLE)
            .font(theme.text(size::UI, 400.0))
            .color(theme.muted)
            .wrap()
            .w_full(),
    );

    if count > 0 {
        let next_open = !open;
        out = out.child(
            row().child(
                focusable(row(), theme)
                    .key("auto-intro-toggle")
                    .h(30.0)
                    .px(space::XS)
                    .gap(space::XS)
                    .center_y()
                    .radius(radius::M)
                    .hover_fill(theme.fg.alpha(0.05))
                    .role("button")
                    .label("How automations work")
                    .on_press(move |s: &mut State| s.automations.intro_choice = Some(next_open))
                    .child(icons::view(
                        if open {
                            &icons::CHEVRON_DOWN
                        } else {
                            &icons::CHEVRON_RIGHT
                        },
                        13.0,
                        theme.faint,
                    ))
                    .child(
                        text("How automations work")
                            .font(theme.text(size::SMALL, 450.0))
                            .color(theme.faint),
                    ),
            ),
        );
    }

    if open {
        out = out.child(how_it_works(theme, narrow));
    }
    out
}

fn how_it_works(theme: &Theme, narrow: bool) -> El {
    let points = [
        (
            &icons::CALENDAR,
            "Schedules",
            "Cron expressions, fixed intervals, or a single time, each evaluated in its own time zone.",
        ),
        (
            &icons::PANEL,
            "Runs",
            "Every run is a new session in the project, listed in the sidebar with a clock badge.",
        ),
        (
            &icons::CLOCK,
            "Auto-delete",
            "Optionally remove run sessions after a period without activity to keep projects tidy.",
        ),
    ];

    let mut grid = if narrow {
        col().w_full()
    } else {
        row().w_full()
    };

    for (i, (ic, title, body)) in points.iter().enumerate() {
        if i > 0 {
            grid = grid.child(if narrow {
                kit::rule(theme)
            } else {
                col().w(1.0).h_full().fill(theme.hairline)
            });
        }
        let card = col()
            .grow(if narrow { 0.0 } else { 1.0 })
            .flex_basis(if narrow { f32::NAN } else { 0.0 })
            .min_w(0.0)
            .px(space::L)
            .py(space::M)
            .gap(space::S)
            .child(
                row()
                    .size(28.0, 28.0)
                    .center()
                    .radius(radius::M)
                    .fill(theme.fg.alpha(0.05))
                    .child(icons::view(ic, 14.0, theme.muted)),
            )
            .child(
                col()
                    .gap(space::HAIR)
                    .child(
                        text((*title).to_owned())
                            .font(theme.text(size::UI, 550.0))
                            .color(theme.fg),
                    )
                    .child(
                        text((*body).to_owned())
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            );
        grid = grid.child(card);
    }

    let tip = row()
        .w_full()
        .px(space::L)
        .py(space::S + 2.0)
        .gap(space::S)
        .items_start()
        .fill(theme.fg.alpha(0.025))
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(icons::view(&icons::MESSAGE, 14.0, theme.faint))
        .child(
            text("You can also ask in chat, e.g. “create an automation that triages new issues every weekday at 9”, or use the automation tools over MCP.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );

    col()
        .key("auto-how-it-works")
        .w_full()
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(grid)
        .child(tip)
}
