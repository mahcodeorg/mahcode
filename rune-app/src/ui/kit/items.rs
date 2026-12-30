//! The larger blocks of a side panel and of a page about one thing: a title bar, a profile head,
//! a labelled meter and a schedule.

use rune::{Color, El, col, row, text};

use super::theme::{radius, size, space};
use super::{Theme, Tone, status, switch_mark};

/// A bar across the top of a pane: what comes first (a back button), the words, the actions.
pub fn title_bar(
    theme: &Theme,
    leading: Option<El>,
    title: &str,
    subtitle: Option<(String, Color)>,
    actions: Vec<El>,
) -> El {
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(title.to_owned())
            .font(theme.text(size::BODY, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if let Some((words, color)) = subtitle {
        names = names.child(
            text(words)
                .font(theme.text(size::SMALL, 450.0))
                .color(color)
                .truncate(),
        );
    }
    row()
        .w_full()
        .h(56.0)
        .shrink_by(0.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .children(leading)
        .child(names)
        .children(actions)
}

/// Who a panel is about.
pub struct Profile<'a> {
    pub picture: El,
    pub name: &'a str,
    pub description: &'a str,
    pub status: (&'a str, Tone),
    /// A second badge, such as the model.
    pub aside: Option<String>,
}

pub fn profile(theme: &Theme, profile: Profile<'_>) -> El {
    let mut words = col().grow(1.0).min_w(0.0).gap(space::XS).child(
        text(profile.name.to_owned())
            .font(theme.text(size::TITLE, 650.0))
            .color(theme.fg)
            .truncate(),
    );
    if !profile.description.is_empty() {
        words = words.child(
            text(profile.description.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .max_lines(2),
        );
    }
    let mut pills = row()
        .w_full()
        .flex_wrap()
        .gap(space::XS)
        .pt(space::HAIR)
        .child(status(theme, profile.status.1, profile.status.0));
    if let Some(aside) = profile.aside {
        pills = pills.child(super::chip(theme, &aside));
    }
    row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(profile.picture)
        .child(words.child(pills))
}

/// A share of something: its name and figures over a bar.
pub struct Meter<'a> {
    pub label: &'a str,
    /// A small mark after the name, such as `2x`.
    pub mark: Option<&'a str>,
    /// Faint words before the figure, such as the time until it resets.
    pub aside: Option<String>,
    pub figure: &'a str,
    pub figure_color: Color,
    pub fraction: Option<f32>,
    pub color: Color,
}

pub fn meter(theme: &Theme, meter: Meter<'_>) -> El {
    meter_inner(theme, meter, false)
}

/// Compact meter for the overview: 5 px gap between label and bar, 2 px vertical padding, 4 px bar height.
pub fn meter_compact(theme: &Theme, meter: Meter<'_>) -> El {
    meter_inner(theme, meter, true)
}

fn meter_inner(theme: &Theme, meter: Meter<'_>, compact: bool) -> El {
    let label_size = if compact { size::TINY } else { size::SMALL };
    let aside_size = if compact { size::MICRO } else { size::TINY };
    let mut name = row().grow(1.0).min_w(0.0).gap(space::S).center_y().child(
        text(meter.label.to_owned())
            .font(theme.text(label_size, 500.0))
            .color(theme.muted)
            .truncate(),
    );
    if let Some(mark) = meter.mark {
        name = name.child(super::count_pill(theme, Tone::Accent, mark));
    }
    let mut line = row().w_full().gap(space::S).center_y().child(name);
    if let Some(aside) = meter.aside {
        line = line.child(
            text(aside)
                .font(theme.text(aside_size, 450.0))
                .color(theme.faint),
        );
    }
    line = line.child(
        text(meter.figure.to_owned())
            .font(theme.text(label_size, 600.0))
            .color(meter.figure_color),
    );
    let mut block = col().w_full().child(line);
    block = if compact {
        block.gap(5.0).py(2.0)
    } else {
        block.gap(space::XS).py(space::HAIR)
    };
    if let Some(fraction) = meter.fraction {
        let bar_h = if compact { 4.0 } else { 5.0 };
        block = block.child(super::rows::bar_sized(theme, fraction, meter.color, bar_h));
    }
    block
}

/// A scheduled thing as it stands.
pub struct Schedule<'a> {
    pub name: &'a str,
    pub on: bool,
    /// The time in words.
    pub words: &'a str,
    /// The technical form, such as a cron line.
    pub detail: &'a str,
    pub next: String,
    /// The last run: its words and tone.
    pub last: Option<(String, Tone)>,
    pub prompt: &'a str,
}

pub fn schedule(theme: &Theme, key: &str, item: Schedule<'_>) -> El {
    let small =
        |words: String, color: Color| text(words).font(theme.text(size::TINY, 450.0)).color(color);
    let mut block = col()
        .key(key.to_owned())
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::XS)
        .radius(radius::M)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    text(item.name.to_owned())
                        .font(theme.text(size::UI, 600.0))
                        .color(if item.on { theme.fg } else { theme.muted })
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(switch_mark(theme, item.on)),
        );
    if !item.words.is_empty() {
        block = block.child(
            text(item.words.to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.chat_fg)
                .wrap()
                .w_full(),
        );
    }
    block = block.child(
        text(item.detail.to_owned())
            .font(theme.mono(size::TINY))
            .color(theme.faint)
            .truncate()
            .w_full(),
    );
    let mut runs = row()
        .w_full()
        .flex_wrap()
        .gap(space::S)
        .center_y()
        .child(small(item.next, theme.muted));
    if let Some((words, tone)) = item.last {
        runs = runs.child(status(theme, tone, &words));
    }
    block = block.child(runs);
    if !item.prompt.is_empty() {
        block = block.child(
            text(item.prompt.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .wrap()
                .w_full()
                .max_lines(2),
        );
    }
    block
}
