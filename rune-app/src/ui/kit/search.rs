//! A one-line filter field.

use rune::{El, TextEdit, row, text_input};

use super::theme::{radius, size, space};
use super::{Theme, icons};

pub fn search_field<S: 'static>(
    theme: &Theme,
    key: &str,
    value: &TextEdit,
    placeholder: &str,
    edit: fn(&mut S) -> &mut TextEdit,
) -> El {
    row()
        .w_full()
        .h(34.0)
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .child(icons::view(&icons::SEARCH, 13.0, theme.faint))
        .child(
            text_input(value, theme.text(size::UI, 400.0))
                .key(key.to_owned())
                .placeholder(placeholder.to_owned(), theme.faint)
                .color(theme.fg)
                .label(placeholder.to_owned())
                .grow(1.0)
                .min_w(0.0)
                .on_edit(edit),
        )
}
