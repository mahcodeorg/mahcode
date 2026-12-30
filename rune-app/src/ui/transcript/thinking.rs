//! The agent's thinking (the web app's `ThinkingBlock`): "Thinking" and the last line while it
//! goes on, "Thought for 8s" after, and all of it when opened.

use rune::{El, Tx, col, row, text};

use super::super::kit::{self, Theme, radius, size, space};
use super::super::{State, copy};

/// `8s`, `1m 5s`, `2h 0m 7s`: as the web app's `formatDuration` in `session/turns.ts`.
fn duration(ms: i64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m {s}s"),
        _ => format!("{h}h {m}m {s}s"),
    }
}

/// The last line of `body` that says something.
fn preview(body: &str) -> &str {
    body.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or("")
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    s: &State,
    theme: &Theme,
    key: &str,
    body: &str,
    (active, duration_ms): (bool, Option<i64>),
    open: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let label = match duration_ms {
        _ if active => "Thinking".to_owned(),
        Some(ms) if ms > 0 => format!("Thought for {}", duration(ms)),
        _ => "Thought".to_owned(),
    };
    let element = format!("think-{key}");
    let row_key = key.to_owned();
    let held = element.clone();
    let press = move |s: &mut State, tx: &mut Tx| {
        tx.keep_on_screen(held.clone());
        s.toggle(&row_key);
    };
    let chevron = if open {
        &kit::icons::CHEVRON_DOWN
    } else {
        &kit::icons::CHEVRON_RIGHT
    };
    let words = if active {
        kit::shimmer(
            theme,
            kit::Shimmer {
                key: format!("shimmer-{key}"),
                font: theme.text(size::SMALL, 500.0),
                color: None,
                highlight: Some(theme.fg),
                active: true,
                reduced_motion,
            },
            &label,
        )
        .shrink_by(0.0)
    } else {
        text(label.clone())
            .font(theme.text(size::SMALL, 500.0))
            .color(theme.muted)
            .shrink_by(0.0)
    };
    let brain = if active { theme.accent } else { theme.muted };
    let line = (!open && active).then(|| preview(body)).unwrap_or("");
    let spoken = if line.is_empty() {
        label
    } else {
        format!("{label} {line}")
    };
    let mut head = kit::focusable(row(), theme)
        .key(element)
        .min_w(0.0)
        .max_w_full()
        .min_h(36.0)
        .py(space::XS)
        .pr(space::S)
        .gap(6.0)
        .radius(radius::S)
        .center_y()
        .role("button")
        .label(spoken)
        .hover_fill(theme.raised.alpha(0.6))
        .on_press(press)
        .child(kit::icons::view(&kit::icons::BRAIN, 14.0, brain))
        .child(words)
        .child(kit::icons::view(chevron, 14.0, theme.muted));
    if !line.is_empty() {
        head = head.child(
            text(line.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint)
                .min_w(0.0)
                .shrink_by(1.0)
                .truncate(),
        );
    }
    let mut bar = row().w_full().min_w(0.0).gap(6.0).center_y().child(head);
    if !open {
        return col().w_full().child(bar);
    }
    let whole = body.trim().to_owned();
    let copied = whole.clone();
    bar = bar.child(copy::button(
        s,
        theme,
        &format!("copy-think-{key}"),
        "Copy thinking",
        narrow,
        move |_| copied.clone(),
    ));
    col()
        .w_full()
        .hover_group()
        .child(bar)
        .child(kit::detail_rail(
            theme,
            text(whole)
                .key(format!("thought-{key}"))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .selectable(true)
                .selection_color(theme.selection),
        ))
}
