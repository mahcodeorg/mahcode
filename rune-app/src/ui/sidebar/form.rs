//! The fields and footer of the "new workspace" and "new project" dialogs.

use rune::{Color, El, IntoPressHandler, TextEdit, Tx, col, row, text, text_input};

use super::super::State;
use super::super::kit::{self, Theme, focusable, radius, size, space};

/// One labelled single-line field. Return submits the dialog; It takes no typing while it waits.
pub(super) struct Entry<'a> {
    pub key: &'a str,
    pub label: &'a str,
    /// Said after the label, quieter: "(optional)".
    pub aside: Option<&'a str>,
    pub hint: Option<&'a str>,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    pub mono: bool,
    pub waiting: bool,
    /// Takes the keyboard when its dialog opens.
    pub autofocus: bool,
    pub edit: fn(&mut State) -> &mut TextEdit,
    pub submit: fn(&mut State, &mut Tx),
}

pub(super) fn field(theme: &Theme, entry: Entry<'_>) -> El {
    let style = if entry.mono {
        theme.mono(size::UI)
    } else {
        theme.text(size::UI, 400.0)
    };
    let mut input = text_input(entry.value, style)
        .key(entry.key.to_owned())
        .placeholder(kit::placeholder(entry.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(entry.label.to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .on_edit(entry.edit)
        .on_submit(entry.submit);
    if entry.autofocus {
        input = input.autofocus();
    }
    if entry.waiting {
        // Still focusable: a field that drops the focus hands it to the close button.
        input = input.read_only(true);
    }
    let mut label = row().gap(space::XS).child(
        text(entry.label.to_owned())
            .font(theme.text(size::TINY, 500.0))
            .color(theme.muted),
    );
    if let Some(aside) = entry.aside {
        label = label.child(
            text(aside.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    }
    let mut frame = row()
        .w_full()
        .min_h(36.0)
        .shrink_by(0.0)
        .px(space::M)
        .center_y()
        .radius(radius::L)
        .fill(theme.fg.alpha(0.04))
        .border(
            1.0,
            if entry.value.focused {
                theme.accent.alpha(0.65)
            } else {
                theme.border
            },
        )
        .child(input);
    if entry.waiting {
        frame = frame.opacity(0.5);
    }
    let mut out = col()
        .w_full()
        .shrink_by(0.0)
        .gap(space::XS)
        .child(label)
        .child(frame);
    if let Some(hint) = entry.hint {
        out = out.child(
            text(hint.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .wrap()
                .w_full(),
        );
    }
    out
}

/// The fill and ink of a dialog's action.
pub(super) fn accent(theme: &Theme) -> (Color, Color) {
    (theme.accent, theme.accent_fg)
}

/// The web's `bg-neutral-900 text-white`, the same in both themes.
pub(super) fn neutral() -> (Color, Color) {
    (
        Color::srgb_u8(0x17, 0x17, 0x17),
        Color::srgb_u8(255, 255, 255),
    )
}

/// Cancel and the dialog's action; `waiting` shows a ring in the action and lets no second press
/// through.
pub(super) fn footer<M, N>(
    theme: &Theme,
    key: &str,
    (action, (fill, ink)): (&str, (Color, Color)),
    waiting: bool,
    reduced_motion: bool,
    cancel: (bool, impl IntoPressHandler<M>),
    submit: impl IntoPressHandler<N>,
) -> El {
    let (can_cancel, on_cancel) = cancel;
    let mut cancel = kit::small_button(
        theme,
        &format!("{key}-cancel"),
        None,
        "Cancel",
        kit::Look::Quiet,
        on_cancel,
    )
    .h(34.0)
    .px(space::L);
    if !can_cancel {
        cancel = cancel.disabled(true).opacity(0.5);
    }
    let mut go = focusable(row(), theme)
        .key(format!("{key}-submit"))
        .h(34.0)
        .px(space::L)
        .gap(6.0)
        .center()
        .radius(radius::M)
        .fill(fill)
        .role("button")
        .label(action.to_owned())
        .on_press(submit);
    if waiting {
        // Not `disabled`: that would drop the keyboard's focus to the close button. The submit
        // itself refuses a second press.
        go = go
            .opacity(0.6)
            .child(kit::spinner_ring(theme, 12.0, ink, reduced_motion));
    }
    row()
        .w_full()
        .shrink_by(0.0)
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .center_y()
        .child(cancel)
        .child(
            go.child(
                text(action.to_owned())
                    .font(theme.text(size::UI, 550.0))
                    .color(ink),
            ),
        )
}

/// What the daemon refused, said under the fields.
pub(super) fn refusal(theme: &Theme, key: &str, why: &str) -> El {
    col()
        .key(format!("{key}-error"))
        .w_full()
        .shrink_by(0.0)
        .px(space::M)
        .py(space::S)
        .radius(radius::L)
        .fill(theme.danger.alpha(0.10))
        .border(1.0, theme.danger.alpha(0.30))
        .role("alert")
        .child(
            text(why.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        )
}
