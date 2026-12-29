//! Quiet lines: the folded run of work, a divider, a note under a message and a progress bar.

use rune::{Color, El, Icon, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable, icons};

/// A grey line such as "Worked ›". Without `on_press` it only says.
pub fn fold_line<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    color: Color,
    open: bool,
    on_press: Option<impl IntoPressHandler<M>>,
) -> El {
    let mut line = row()
        .key(key.to_owned())
        .self_start()
        .h(24.0)
        .gap(space::XS)
        .radius(radius::S)
        .center_y()
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(color),
        );
    if let Some(on_press) = on_press {
        let chevron = if open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        line = focusable(line, theme)
            .role("button")
            .label(label.to_owned())
            .hover_fill(theme.raised)
            .on_press(on_press)
            .child(icons::view(chevron, 13.0, color));
    }
    line
}

/// A rule across the column with a pill in the middle.
pub fn divider<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    open: bool,
    on_press: Option<impl IntoPressHandler<M>>,
) -> El {
    let rule = || el().h(1.0).grow(1.0).fill(theme.border);
    let mut pill = row()
        .key(key.to_owned())
        .h(26.0)
        .px(space::M)
        .gap(space::S)
        .radius(radius::PILL)
        .center_y()
        .border(1.0, theme.border)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.muted),
        );
    if let Some(on_press) = on_press {
        let chevron = if open {
            &icons::CHEVRON_UP
        } else {
            &icons::CHEVRON_DOWN
        };
        pill = focusable(pill, theme)
            .role("button")
            .label(label.to_owned())
            .hover_fill(theme.raised)
            .on_press(on_press)
            .child(icons::view(chevron, 12.0, theme.faint));
    }
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(rule())
        .child(pill)
        .child(rule())
}

/// An icon and a few faint words, such as what a message waits for.
pub fn meta_line(theme: &Theme, icon: &'static Icon, label: &str, color: Color) -> El {
    row()
        .gap(space::XS)
        .center_y()
        .child(icons::view(icon, 12.0, color))
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(color),
        )
}

/// A long operation: what it does, where it stands among `steps`, and a line of detail.
pub fn progress(theme: &Theme, title: &str, detail: &str, steps: usize, current: usize) -> El {
    let mut bar = row().w_full().gap(space::S);
    for step in 0..steps.max(1) {
        let fill = match step.cmp(&current) {
            std::cmp::Ordering::Less => theme.accent,
            std::cmp::Ordering::Equal => theme.accent.alpha(0.5),
            std::cmp::Ordering::Greater => theme.border,
        };
        bar = bar.child(el().h(4.0).grow(1.0).radius(radius::PILL).fill(fill));
    }
    col()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(
            text(title.to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg)
                .wrap(),
        )
        .child(bar)
        .child(
            text(detail.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint)
                .wrap(),
        )
}
