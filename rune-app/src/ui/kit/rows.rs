//! The lines inside a card: a fact with its icon, a list entry, a meter, an on/off mark and what
//! is said while there is nothing to show.

use rune::{Color, Cycle, El, Icon, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{SHIMMER_SECS, Theme, dot, focusable, icons};

/// An icon and one line about it. Not pressable.
pub fn info_row(theme: &Theme, icon: &'static Icon, label: &str, value: &str, color: Color) -> El {
    row()
        .w_full()
        .min_h(24.0)
        .gap(space::S)
        .center_y()
        .child(icons::view(icon, 13.0, color))
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(color)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(value.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.faint)
                .max_w(190.0)
                .truncate(),
        )
}

/// Which parts of an [`Entry`] pulse or shimmer while active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntryLive {
    pub dot: bool,
    pub title: bool,
    pub reduced_motion: bool,
}

/// One entry of a list.
pub struct Entry<'a> {
    pub dot: Color,
    pub title: &'a str,
    pub title_color: Color,
    /// A second, faint line.
    pub detail: Option<String>,
    /// Words or a badge at the right.
    pub trailing: Option<El>,
    /// Marks the entry that is shown elsewhere.
    pub selected: bool,
    /// Motion flags for running entries.
    pub live: EntryLive,
}

/// `key` names the pressable part; `action` sits beside it, such as a stop button.
pub fn entry<M>(
    theme: &Theme,
    key: &str,
    entry: Entry<'_>,
    on_press: Option<impl IntoPressHandler<M>>,
    action: Option<El>,
) -> El {
    entry_inner(theme, key, entry, on_press, action, false, None)
}

/// Compact single-line 28 px entry for the overview, with dot aligned under 14 px icons.
pub fn entry_compact<M>(
    theme: &Theme,
    key: &str,
    entry: Entry<'_>,
    on_press: Option<impl IntoPressHandler<M>>,
    action: Option<El>,
    help: Option<String>,
) -> El {
    entry_inner(theme, key, entry, on_press, action, true, help)
}

fn entry_inner<M>(
    theme: &Theme,
    key: &str,
    entry: Entry<'_>,
    on_press: Option<impl IntoPressHandler<M>>,
    action: Option<El>,
    compact: bool,
    help: Option<String>,
) -> El {
    let title_font = theme.text(if compact { size::SMALL } else { size::UI }, 500.0);
    let title_el = if entry.live.title {
        super::shimmer(
            theme,
            super::Shimmer {
                key: format!("{key}-title"),
                font: title_font,
                color: Some(theme.muted),
                highlight: Some(theme.fg),
                active: true,
                reduced_motion: entry.live.reduced_motion,
            },
            entry.title,
        )
    } else {
        text(entry.title.to_owned())
            .font(title_font)
            .color(entry.title_color)
            .truncate()
    };
    let mut words = col().grow(1.0).min_w(0.0).child(title_el);
    if !compact && let Some(detail) = entry.detail {
        words = words.child(
            text(detail)
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .truncate(),
        );
    }
    let dot_box = if compact { 14.0 } else { 16.0 };
    let dot_el = row()
        .w(dot_box)
        .h(dot_box)
        .shrink_by(0.0)
        .center()
        .child(if entry.live.dot {
            super::pulse_dot(
                format!("{key}-dot"),
                8.0,
                entry.dot,
                true,
                entry.live.reduced_motion,
            )
        } else {
            dot(entry.dot, 8.0)
        });
    let mut line = row()
        .key(key.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S)
        .center_y()
        .radius(if compact { radius::S } else { radius::M })
        .child(dot_el)
        .child(words)
        .children(entry.trailing);
    line = if compact {
        line.h(28.0).px(space::XS)
    } else {
        line.py(space::XS).px(space::S)
    };
    if let Some(help) = help {
        line = line.help(help);
    }
    if let Some(on_press) = on_press {
        line = focusable(line, theme)
            .role("button")
            .label(entry.title.to_owned())
            .hover_fill(if compact {
                theme.fg.alpha(0.05)
            } else {
                theme.raised
            })
            .on_press(on_press);
    }
    if entry.selected {
        line = line.fill(if compact {
            theme.fg.alpha(0.06)
        } else {
            theme.raised
        });
    }
    row()
        .w_full()
        .gap(space::XS)
        .center_y()
        .child(line)
        .children(action)
}

/// A thin bar filled to `fraction`.
pub fn bar(theme: &Theme, fraction: f32, color: Color) -> El {
    bar_sized(theme, fraction, color, 5.0)
}

/// A thin bar filled to `fraction` with an explicit height.
pub fn bar_sized(theme: &Theme, fraction: f32, color: Color, height: f32) -> El {
    row()
        .w_full()
        .h(height)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .fill(theme.border.alpha(0.7))
        .child(
            el().h(height)
                .w_frac(fraction.clamp(0.0, 1.0))
                .radius(radius::PILL)
                .fill(color),
        )
}

/// Shows whether something is on. It is not a switch: nothing happens on a press.
pub fn switch_mark(theme: &Theme, on: bool) -> El {
    let knob =
        el().size(10.0, 10.0)
            .radius(5.0)
            .fill(if on { theme.accent_fg } else { theme.faint });
    let track = row()
        .size(24.0, 14.0)
        .shrink_by(0.0)
        .px(2.0)
        .radius(radius::PILL)
        .center_y()
        .role("img")
        .label(if on { "On" } else { "Off" })
        .fill(if on { theme.accent } else { theme.raised })
        .child(knob);
    if on {
        track.justify_end()
    } else {
        track.justify_start()
    }
}

/// A faint or red sentence, wrapped.
pub fn note(theme: &Theme, message: &str, color: Color) -> El {
    text(message.to_owned())
        .font(theme.text(size::SMALL, 400.0))
        .color(color)
        .wrap()
        .w_full()
}

/// How a placeholder bar breathes: a gentle dip of its fill in the shimmer's `2.2 s` rhythm.
const SKELETON_BREATH: &[(f32, f32)] = &[(0.0, 1.0), (0.5, 0.5), (1.0, 1.0)];
/// Each bar starts its breath this much of a loop after the one above, so the dip runs down.
const SKELETON_STAGGER: f32 = 0.12;

/// Placeholder bars while the first answer is on its way. Each bar's own fill breathes (no
/// layer); under reduced motion the bars stand still.
pub fn skeleton(theme: &Theme, lines: usize, animate: bool) -> El {
    let mut block = col().w_full().gap(space::S).py(space::XS).label("Loading");
    for i in 0..lines {
        let width = [0.85, 0.6, 0.72][i % 3];
        let bar = el()
            .h(9.0)
            .w_frac(width)
            .radius(radius::PILL)
            .fill(theme.raised)
            .a11y_hidden();
        let bar = if animate && theme.avatar_motion {
            bar.cycle(Cycle {
                period: SHIMMER_SECS as f32,
                phase: i as f32 * SKELETON_STAGGER,
                stops: SKELETON_BREATH,
                still: 1.0,
                fps: Cycle::DISPLAY_RATE,
            })
        } else {
            bar
        };
        block = block.child(bar);
    }
    block
}

/// A boxed problem, with a way to try again.
pub fn error<M>(
    theme: &Theme,
    key: &str,
    message: &str,
    on_retry: Option<impl IntoPressHandler<M>>,
) -> El {
    let mut block = row()
        .key(key.to_owned())
        .w_full()
        .px(space::S)
        .py(space::XS)
        .gap(space::S)
        .center_y()
        .radius(radius::S)
        .fill(theme.danger.alpha(0.10))
        .child(
            text(message.to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    if let Some(on_retry) = on_retry {
        block = block.child(super::small_button(
            theme,
            &format!("{key}-retry"),
            None,
            "Retry",
            super::Look::Quiet,
            on_retry,
        ));
    }
    block
}
