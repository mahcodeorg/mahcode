//! A question with two answers to pick from before going on.

use rune::{El, Key, KeyEvent, Tx, col, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable, link_button};

pub struct Choice<'a> {
    pub title: &'a str,
    /// A word of advice beside the title.
    pub badge: Option<&'a str>,
    pub text: &'a str,
    pub chosen: bool,
    pub enabled: bool,
}

/// Why an answer is not there, with the way to change that.
pub struct Hint<'a, S> {
    pub text: &'a str,
    pub link: &'a str,
    pub open: fn(&mut S, &mut Tx),
}

pub struct Choices<'a, S> {
    pub key: &'a str,
    pub title: &'a str,
    pub question: &'a str,
    pub options: [Choice<'a>; 2],
    pub side_by_side: bool,
    pub hint: Option<Hint<'a, S>>,
    pub error: Option<&'a str>,
    /// The label of the button that goes on.
    pub confirm: &'a str,
    pub busy: bool,
    /// Buttons big enough for a finger.
    pub touch: bool,
}

/// The options are keyed `<key>-0` and `<key>-1`. With one of them focused, the arrows change
/// the choice and Return goes on; Escape anywhere in the card cancels.
pub fn choice_card<S: 'static>(
    theme: &Theme,
    spec: Choices<'_, S>,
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
    let keys = [format!("{}-0", spec.key), format!("{}-1", spec.key)];
    let enabled = [spec.options[0].enabled, spec.options[1].enabled];
    let busy = spec.busy;
    let height = if spec.touch { 44.0 } else { 34.0 };
    let options = spec.options.into_iter().enumerate().map(|(index, option)| {
        let border = if option.chosen {
            theme.accent.alpha(0.7)
        } else {
            theme.border
        };
        let mut title = row().w_full().gap(space::S).center_y().child(
            text(option.title.to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        );
        if let Some(badge) = option.badge {
            title = title.child(
                text(badge.to_owned())
                    .font(theme.text(size::SMALL - 1.0, 400.0))
                    .color(theme.accent),
            );
        }
        let mut view = focusable(col(), theme)
            .key(format!("{}-{index}", spec.key))
            .w_full()
            .min_w(0.0)
            .gap(space::HAIR)
            .px(space::M)
            .py(space::S)
            .radius(radius::M)
            .border(1.0, border)
            .role("radio")
            .label(option.title.to_owned())
            .child(title)
            .child(line(option.text, size::SMALL, 400.0, theme.muted));
        if spec.side_by_side {
            view = view.grow(1.0).flex_basis(0.0);
        }
        if option.chosen {
            view = view.fill(theme.accent.alpha(0.08));
        }
        if option.enabled && !busy {
            view.on_press(move |s: &mut S, tx: &mut Tx| pick(s, index, tx))
        } else {
            view.disabled(true).opacity(0.6)
        }
    });
    let group = if spec.side_by_side { row() } else { col() };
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
        .child(group.w_full().gap(space::S).children(options))
        .on_key_preview(move |s: &mut S, event: &KeyEvent, tx: &mut Tx| {
            if event.mods != rune::Mods::default() {
                return false;
            }
            if event.key == Key::Escape && !busy {
                cancel(s, tx);
                return true;
            }
            let Some(at) = keys.iter().position(|k| tx.focused() == Some(k.as_str())) else {
                return false;
            };
            match event.key {
                Key::Enter if !busy => confirm(s, tx),
                Key::Up | Key::Down | Key::Left | Key::Right if !busy => {
                    if enabled[1 - at] {
                        pick(s, 1 - at, tx);
                        tx.focus(keys[1 - at].clone(), true);
                    }
                }
                _ => return false,
            }
            true
        });
    if let Some(hint) = spec.hint {
        let open = hint.open;
        card = card.child(
            col()
                .w_full()
                .items_start()
                .child(line(hint.text, size::SMALL, 400.0, theme.muted))
                .child(
                    link_button(theme, &format!("{}-hint", spec.key), hint.link, open)
                        .min_h(height)
                        .center(),
                ),
        );
    }
    if let Some(error) = spec.error {
        card = card.child(
            line(error, size::SMALL, 400.0, theme.danger)
                .key(format!("{}-error", spec.key))
                .role("alert"),
        );
    }
    let mut dismiss = link_button(theme, &format!("{}-cancel", spec.key), "Cancel", cancel)
        .h(height)
        .px(space::M)
        .center();
    let mut go = primary(
        theme,
        &format!("{}-confirm", spec.key),
        spec.confirm,
        height,
        confirm,
    );
    if busy {
        dismiss = dismiss.disabled(true).opacity(0.6);
        go = go.disabled(true).opacity(0.6);
    }
    card.child(
        row()
            .key(format!("{}-buttons", spec.key))
            .w_full()
            .gap(space::M)
            .justify_end()
            .center_y()
            .child(dismiss)
            .child(go),
    )
}

fn primary<S: 'static>(
    theme: &Theme,
    key: &str,
    label: &str,
    height: f32,
    confirm: fn(&mut S, &mut Tx),
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .h(height)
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
