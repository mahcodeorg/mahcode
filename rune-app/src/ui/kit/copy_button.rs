//! The "Copy" button: an icon and a word, which say "Copied" for a moment after a press.

use rune::{Color, El, IntoPressHandler, TextStyle, col, row, text};

use super::theme::{radius, size};
use super::{Theme, icons};

/// What the button takes from the theme, small enough to be kept by a closure that draws one
/// later (a markdown code frame).
#[derive(Clone, Copy, Debug)]
pub struct CopyLook {
    font: TextStyle,
    faint: Color,
    raised: Color,
    success: Color,
    accent: Color,
    surface: Color,
    border: Color,
}

impl CopyLook {
    pub fn new(theme: &Theme) -> CopyLook {
        CopyLook {
            font: theme.text(size::TINY, 500.0),
            faint: theme.faint,
            raised: theme.raised,
            success: theme.success,
            accent: theme.accent,
            surface: theme.panel,
            border: theme.border,
        }
    }
}

/// How one button looks now.
#[derive(Clone, Copy, Debug)]
pub struct Copy<'a> {
    pub key: &'a str,
    /// What a screen reader is told: "Copy code".
    pub label: &'a str,
    pub copied: bool,
    /// Shown only while its hover group is hovered or it has keyboard focus.
    pub reveal: bool,
    /// On a card of its own, for a button that lies over text.
    pub boxed: bool,
}

/// Beside other things the button is as wide with "Copied" as with "Copy": the longer word holds
/// the room. A boxed one has nothing beside it and fits its word.
pub fn copy_button<M>(look: CopyLook, spec: Copy<'_>, on_press: impl IntoPressHandler<M>) -> El {
    let (word, icon, ink) = if spec.copied {
        ("Copied", &icons::TICK, look.success)
    } else {
        ("Copy", &icons::COPY, look.faint)
    };
    let shown = text(word).font(look.font).color(ink);
    let words = if spec.boxed {
        shown
    } else {
        col()
            .child(
                text("Copied")
                    .font(look.font)
                    .color(Color::TRANSPARENT)
                    .a11y_hidden(),
            )
            .child(shown.pin(Some(0.0), Some(0.0), None, None))
    };
    let mut button = row()
        .key(spec.key.to_owned())
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 1.0, look.accent)
        .cursor(rune::Cursor::Pointer)
        .shrink_by(0.0)
        .px(6.0)
        .py(2.0)
        .gap(4.0)
        .radius(radius::S)
        .center_y()
        .role("button")
        .label(if spec.copied { "Copied" } else { spec.label }.to_owned())
        .hover_fill(look.raised)
        .on_press(on_press)
        .child(icons::view(icon, 12.0, ink))
        .child(words);
    if spec.boxed {
        button = button
            .self_start()
            .fill(look.surface)
            .border(1.0, look.border.alpha(0.6));
    }
    if spec.reveal && !spec.copied {
        button = button.group_opacity(0.0, 1.0);
    }
    button
}
