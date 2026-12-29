//! A one-line search or filter field.

use rune::{El, TextEdit, Tx, row, text_input};

use super::theme::{radius, size, space};
use super::{Theme, icons, placeholder};

pub struct Search<'a> {
    pub key: &'a str,
    pub value: &'a TextEdit,
    pub placeholder: &'a str,
    /// Takes the keyboard when it comes on screen.
    pub autofocus: bool,
}

/// `edit` is the text behind the value; `changed` follows every change the person makes.
pub fn search_field<S: 'static>(
    theme: &Theme,
    spec: Search<'_>,
    edit: impl Fn(&mut S) -> &mut TextEdit + 'static,
    changed: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let mut input = text_input(spec.value, theme.text(size::UI, 400.0))
        .key(spec.key.to_owned())
        .placeholder(placeholder(spec.placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label(spec.placeholder.to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .on_edit(edit)
        .on_input_change(changed);
    if spec.autofocus {
        input = input.autofocus();
    }
    let border = if spec.value.focused {
        theme.accent.alpha(0.55)
    } else {
        theme.border
    };
    row()
        .w_full()
        .h(36.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, border)
        .child(icons::view(&icons::SEARCH, 14.0, theme.faint))
        .child(input)
}
