//! A question with two answers to pick from before going on.

use rune::{El, Tx, col, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable, link_button};

pub struct Choice<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub chosen: bool,
    pub enabled: bool,
}

pub struct Choices<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub question: &'a str,
    pub options: [Choice<'a>; 2],
    pub error: Option<&'a str>,
    /// The label of the button that goes on.
    pub confirm: &'a str,
    pub busy: bool,
}

pub fn choice_card<S: 'static>(
    theme: &Theme,
    spec: Choices<'_>,
    pick: fn(&mut S, usize, &mut Tx),
    confirm: fn(&mut S, &mut Tx),
    cancel: fn(&mut S, &mut Tx),
) -> El {
    let line = |s: &str, points: f32, weight: f32, color| {
        text(s.to_owned())
            .font(theme.text(points, weight))
            .color(color)
            .wrap()
            .w_full()
    };
    let options = spec.options.into_iter().enumerate().map(|(index, option)| {
        let border = if option.chosen {
            theme.accent.alpha(0.7)
        } else {
            theme.border
        };
        let mut view = focusable(col(), theme)
            .key(format!("{}-{index}", spec.key))
            .w_full()
            .gap(space::HAIR)
            .px(space::M)
            .py(space::S)
            .radius(radius::M)
            .border(1.0, border)
            .role("radio")
            .label(option.title.to_owned())
            .child(line(option.title, size::UI, 600.0, theme.fg))
            .child(line(option.text, size::SMALL, 400.0, theme.muted));
        if option.chosen {
            view = view.fill(theme.accent.alpha(0.08));
        }
        if option.enabled {
            view.on_press(move |s: &mut S, tx: &mut Tx| pick(s, index, tx))
        } else {
            view.disabled(true).opacity(0.6)
        }
    });
    let mut card = col()
        .key(spec.key.to_owned())
        .w_full()
        .gap(space::S)
        .padding(space::M)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .child(line(spec.title, size::CARD, 600.0, theme.fg))
        .child(line(spec.question, size::SMALL, 400.0, theme.muted))
        .children(options);
    if let Some(error) = spec.error {
        card = card.child(line(error, size::SMALL, 400.0, theme.danger));
    }
    let mut actions = row().w_full().gap(space::M).justify_end().center_y();
    if !spec.busy {
        actions = actions
            .child(link_button(theme, "switch-cancel", "Cancel", cancel))
            .child(primary(theme, spec.confirm, confirm));
    } else {
        actions = actions.child(line(spec.confirm, size::SMALL, 400.0, theme.faint));
    }
    card.child(actions)
}

fn primary<S: 'static>(theme: &Theme, label: &str, confirm: fn(&mut S, &mut Tx)) -> El {
    focusable(row(), theme)
        .key("switch-confirm")
        .h(32.0)
        .px(space::L)
        .radius(radius::M)
        .center()
        .role("button")
        .fill(theme.accent)
        .child(
            text(label.to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(theme.accent_fg),
        )
        .on_press(confirm)
}
