//! Dots, badges, chips, buttons and the full-pane note.

use rune::{Align, Color, Cursor, El, Icon, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, Tone, icons};

/// The keyboard focus ring every control shows.
pub fn focusable(control: El, theme: &Theme) -> El {
    control
        .focusable(true)
        // Return presses a focused control, as in the web app.
        .press_on_return()
        .focus_ring(2.0, 1.0, theme.accent)
        .cursor(Cursor::Pointer)
}

pub fn dot(color: Color, side: f32) -> El {
    el().size(side, side).radius(side / 2.0).fill(color)
}

/// An uppercase pill that names what a card is.
pub fn badge(theme: &Theme, tone: Tone, icon: Option<&'static Icon>, label: &str) -> El {
    let shades = theme.shades(tone);
    let mut pill = row()
        .h(20.0)
        .px(space::S)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .center_y()
        .fill(shades.pill)
        .border(1.0, shades.pill_border);
    if let Some(icon) = icon {
        pill = pill.child(icons::view(icon, 12.0, shades.ink));
    }
    pill.child(
        text(label.to_uppercase())
            .font(theme.text(size::TINY, 600.0))
            .color(shades.ink),
    )
}

/// A round-ended state word, such as `completed`.
pub fn status(theme: &Theme, tone: Tone, label: &str) -> El {
    let shades = theme.shades(tone);
    row()
        .h(20.0)
        .px(space::S)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .center_y()
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 550.0))
                .color(shades.ink),
        )
}

/// A small boxed piece of machine text: an id, a folder, a branch.
pub fn chip(theme: &Theme, label: &str) -> El {
    row()
        .h(20.0)
        .min_w(0.0)
        .max_w(200.0)
        .px(space::S)
        .gap(space::XS)
        .radius(radius::S)
        .center_y()
        .border(1.0, theme.border)
        .child(
            text(label.to_owned())
                .font(theme.mono(size::TINY))
                .color(theme.muted)
                .truncate(),
        )
}

pub fn icon_button<M>(
    theme: &Theme,
    key: &str,
    icon: &'static Icon,
    label: &str,
    on_press: impl IntoPressHandler<M>,
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label(label.to_owned())
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(icons::view(icon, 14.0, theme.muted))
}

pub fn button<M>(theme: &Theme, key: &str, label: &str, on_press: impl IntoPressHandler<M>) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .h(32.0)
        .px(space::L)
        .radius(radius::M)
        .center()
        .role("button")
        .fill(theme.raised)
        .border(1.0, theme.border)
        .hover_fill(theme.border)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg),
        )
}

/// How much a [`small_button`] asks for attention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Quiet,
    Accent,
    Danger,
}

/// A compact button for card headers, lists and dialogs.
pub fn small_button<M>(
    theme: &Theme,
    key: &str,
    icon: Option<&'static Icon>,
    label: &str,
    look: Look,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let (ink, fill, border) = match look {
        Look::Quiet => (theme.fg, theme.canvas, theme.border),
        Look::Accent => {
            let shades = theme.shades(Tone::Accent);
            (shades.ink, shades.pill, shades.pill_border)
        }
        Look::Danger => {
            let shades = theme.shades(Tone::Danger);
            (shades.ink, shades.pill, shades.pill_border)
        }
    };
    compact(theme, key, icon, label, (ink, fill, border))
        .hover(theme.fg.alpha(0.06))
        .on_press(on_press)
}

/// A [`small_button`] that cannot be used now: one faint look for every [`Look`], made of
/// 35%-contrast theme colours (no `.opacity()` layer). Same size as the enabled one.
pub fn disabled_small_button(
    theme: &Theme,
    key: &str,
    icon: Option<&'static Icon>,
    label: &str,
) -> El {
    let colors = (theme.fg.alpha(0.35), theme.canvas, theme.border.alpha(0.35));
    compact(theme, key, icon, label, colors)
        .disabled(true)
        .cursor(Cursor::Default)
        // Without a handler a press would fall through to a pressable row underneath.
        .hit()
}

/// [`small_button`], or [`disabled_small_button`] while `off`.
pub fn small_button_unless<M>(
    off: bool,
    theme: &Theme,
    key: &str,
    icon: Option<&'static Icon>,
    label: &str,
    look: Look,
    on_press: impl IntoPressHandler<M>,
) -> El {
    if off {
        disabled_small_button(theme, key, icon, label)
    } else {
        small_button(theme, key, icon, label, look, on_press)
    }
}

fn compact(
    theme: &Theme,
    key: &str,
    icon: Option<&'static Icon>,
    label: &str,
    (ink, fill, border): (Color, Color, Color),
) -> El {
    let mut button = focusable(row(), theme)
        .key(key.to_owned())
        .h(26.0)
        .px(space::M)
        .gap(space::XS)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label(label.to_owned())
        .fill(fill)
        .border(1.0, border);
    if let Some(icon) = icon {
        button = button.child(icons::view(icon, 12.0, ink));
    }
    button.child(
        text(label.to_owned())
            .font(theme.text(size::SMALL, 550.0))
            .color(ink),
    )
}

/// A title and a hint in the middle of a pane.
pub fn centered_note(theme: &Theme, title: &str, hint: &str) -> El {
    let note = col()
        .w_full()
        .h_full()
        .center()
        .gap(space::S)
        .padding(space::XL)
        .child(
            text(title.to_owned())
                .font(theme.text(size::TITLE, 600.0))
                .color(theme.fg),
        );
    if hint.is_empty() {
        return note;
    }
    note.child(
        text(hint.to_owned())
            .font(theme.text(size::CARD, 400.0))
            .color(theme.faint)
            .wrap()
            .max_w(380.0)
            .align(Align::Center),
    )
}
