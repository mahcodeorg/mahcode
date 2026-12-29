//! What a live chat says around the transcript: a lost connection, a jump to new messages, a
//! bot waiting for an answer, and how far a sent message got.

use rune::{Align, El, IntoPressHandler, col, row, text};

use super::theme::{Tone, radius, size, space};
use super::{Theme, badge, dot, focusable, icons};

/// A quiet one-line state strip, such as a lost connection.
pub fn banner(theme: &Theme, key: &str, tone: Tone, message: &str) -> El {
    let shades = theme.shades(tone);
    row()
        .key(key.to_owned())
        .max_w_full()
        .px(space::M)
        .py(space::XS)
        .gap(space::S)
        .radius(radius::PILL)
        .center_y()
        .fill(shades.wash)
        .border(1.0, shades.wash_border)
        .child(dot(shades.ink, 7.0))
        .child(
            text(message.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.muted)
                .truncate()
                .selectable(true)
                .selection_color(theme.selection),
        )
}

/// A floating button that brings the reader to the end.
pub fn jump_button<M>(theme: &Theme, label: &str, on_press: impl IntoPressHandler<M>) -> El {
    focusable(row(), theme)
        .key("jump")
        .h(32.0)
        .px(space::M)
        .gap(space::S)
        .radius(radius::PILL)
        .center_y()
        .role("button")
        .label(label.to_owned())
        .fill(theme.raised)
        .border(1.0, theme.border)
        .shadow(
            4.0,
            14.0,
            rune::Color::BLACK.alpha(if theme.dark { 0.45 } else { 0.14 }),
        )
        .hover_fill(theme.border)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.fg),
        )
        .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted))
}

/// A card for something only the person can answer: a title, what is asked, its choices and
/// where to answer it.
pub fn ask_card(theme: &Theme, title: &str, body: &str, choices: &[String], note: &str) -> El {
    let shades = theme.shades(Tone::Attention);
    let mut card = col()
        .key("ask")
        .w_full()
        .gap(space::S)
        .px(space::L)
        .py(space::M)
        .radius(radius::L)
        .fill(shades.wash)
        .border(1.0, shades.wash_border)
        .child(
            row()
                .w_full()
                .child(badge(theme, Tone::Attention, None, title)),
        );
    if !body.is_empty() {
        card = card.child(
            text(body.to_owned())
                .font(theme.text(size::CARD, 400.0))
                .color(theme.fg)
                .wrap()
                .max_lines(8)
                .w_full()
                .selectable(true)
                .selection_color(theme.selection),
        );
    }
    for choice in choices {
        card = card.child(
            row()
                .w_full()
                .gap(space::S)
                .child(
                    text("•")
                        .font(theme.text(size::UI, 400.0))
                        .color(theme.faint),
                )
                .child(
                    text(choice.clone())
                        .font(theme.text(size::UI, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0)
                        .selectable(true)
                        .selection_color(theme.selection),
                ),
        );
    }
    card.child(
        text(note.to_owned())
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.faint)
            .wrap()
            .w_full()
            .align(Align::Start),
    )
}

/// A small text button for the line under a message.
pub fn link_button<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    on_press: impl IntoPressHandler<M>,
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .px(space::XS)
        .radius(radius::S)
        .role("button")
        .label(label.to_owned())
        .hover_fill(theme.raised)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 600.0))
                .color(theme.accent),
        )
}

/// The line under a sent message that has not landed: what is happening and what can be done.
pub fn delivery_line(theme: &Theme, tone: Tone, label: &str, actions: Vec<El>) -> El {
    let ink = if tone == Tone::Neutral {
        theme.faint
    } else {
        theme.shades(tone).ink
    };
    row()
        .max_w_full()
        .gap(space::S)
        .center_y()
        .justify_end()
        .flex_wrap()
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(ink)
                .wrap()
                .min_w(0.0),
        )
        .children(actions)
}

/// A rounded tonal notice box for settings pages (muted, danger, warn, success).
pub fn notice(theme: &Theme, key: &str, tone: Tone, content: impl Into<String>) -> El {
    let message = content.into();
    let (fill, border, ink) = match tone {
        Tone::Neutral => (theme.fg.alpha(0.03), theme.hairline, theme.muted),
        other => {
            let shades = theme.shades(other);
            (shades.wash, shades.wash_border, shades.ink)
        }
    };
    let mut box_el = col()
        .key(key.to_owned())
        .w_full()
        .px(space::L)
        .py(space::M)
        .radius(radius::L)
        .fill(fill)
        .border(1.0, border)
        .child(
            text(message)
                .font(theme.text(size::SMALL, 450.0))
                .color(ink)
                .wrap()
                .w_full()
                .selectable(true)
                .selection_color(theme.selection),
        );
    if tone == Tone::Danger {
        box_el = box_el.role("alert");
    }
    box_el
}

/// A notice box with custom children (for example a message and an action button).
pub fn notice_box(theme: &Theme, key: &str, tone: Tone, body: El) -> El {
    let (fill, border) = match tone {
        Tone::Neutral => (theme.fg.alpha(0.03), theme.hairline),
        other => {
            let shades = theme.shades(other);
            (shades.wash, shades.wash_border)
        }
    };
    let mut box_el = col()
        .key(key.to_owned())
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .radius(radius::L)
        .fill(fill)
        .border(1.0, border)
        .child(body);
    if tone == Tone::Danger {
        box_el = box_el.role("alert");
    }
    box_el
}
