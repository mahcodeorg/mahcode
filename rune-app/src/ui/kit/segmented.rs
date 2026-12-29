//! Reusable segmented tab bar.

use rune::{Color, El, Transition, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable};

/// One option of [`segmented`].
pub struct Segment<'a, T: Copy + PartialEq + 'static> {
    pub value: T,
    pub label: String,
    pub _marker: std::marker::PhantomData<&'a ()>,
}

impl<T: Copy + PartialEq + 'static> Segment<'_, T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            _marker: std::marker::PhantomData,
        }
    }
}

pub fn segmented<S: 'static, T: Copy + PartialEq + 'static>(
    theme: &Theme,
    key: &str,
    aria_label: &str,
    options: &[Segment<'_, T>],
    active: T,
    on_change: impl Fn(&mut S, T) + Clone + 'static,
) -> El {
    let mut bar = row()
        .key(key.to_owned())
        .w_full()
        .padding(3.0)
        .gap(2.0)
        .radius(radius::M)
        .fill(theme.fg.alpha(if theme.dark { 0.06 } else { 0.05 }))
        .border(1.0, theme.hairline)
        .role("tablist")
        .label(aria_label.to_owned());
    for (idx, opt) in options.iter().enumerate() {
        let selected = opt.value == active;
        let val = opt.value;
        let cb = on_change.clone();
        let tab = focusable(row(), theme)
            .key(format!("{key}-{idx}"))
            .grow(1.0)
            .min_w(0.0)
            .h(30.0)
            .px(space::S)
            .center()
            .radius(radius::S)
            .role("tab")
            .checked(selected)
            .label(opt.label.clone())
            .fill(if selected {
                theme.panel
            } else {
                Color::srgb_u8(0, 0, 0).alpha(0.0)
            })
            .hover_fill(if selected { theme.panel } else { theme.hover })
            .border(
                1.0,
                if selected {
                    theme.border
                } else {
                    Color::srgb_u8(0, 0, 0).alpha(0.0)
                },
            )
            .transition(Transition::opacity())
            .on_press(move |s: &mut S| cb(s, val))
            .child(
                text(opt.label.clone())
                    .font(theme.text(size::SMALL, if selected { 600.0 } else { 450.0 }))
                    .color(if selected { theme.fg } else { theme.muted })
                    .truncate(),
            );
        bar = bar.child(tab);
    }
    bar
}
