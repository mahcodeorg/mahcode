//! A surface over the window: hung from the control that opened it, or a sheet at the bottom of
//! a narrow window. It traps the focus; Escape and a click outside ask to close it.

use rune::{Align, Color, El, Shadow, Side, Tx, col, row};

use super::Theme;
use super::theme::{radius, space};

pub struct Popover<'a> {
    pub key: &'a str,
    /// Key of the control it hangs from.
    pub anchor: &'a str,
    /// A full-width sheet, for narrow windows.
    pub sheet: bool,
    pub width: f32,
    pub height: f32,
    /// Which end of the anchor the popover lines up with.
    pub align: Align,
}

/// Put it last in the window's root, so that nothing clips it.
pub fn popover<S: 'static>(
    theme: &Theme,
    spec: Popover<'_>,
    dismiss: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    let surface = col()
        .key(spec.key.to_owned())
        .h(spec.height)
        .min_h(0.0)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .role("dialog")
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .modal_tx(true, dismiss)
        .child(content);
    if !spec.sheet {
        // Fitted: in a low window it is only as tall as the room above, and its list scrolls.
        return surface.w(spec.width).radius(radius::XL).anchored_fit(
            spec.anchor,
            Side::Top,
            spec.align,
            space::S,
        );
    }
    col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pt(theme.insets.top)
        .pb(theme.insets.bottom_or_keyboard())
        .pl(theme.insets.left)
        .pr(theme.insets.right)
        .fill(Color::srgb(0x000000).alpha(0.45))
        .child(row().grow(1.0))
        .child(surface.w_full().radius(radius::XL))
}
