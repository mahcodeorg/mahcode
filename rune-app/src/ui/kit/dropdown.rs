//! A surface that floats under the control that opened it, above everything else: it takes no
//! room in the form. Escape and a press outside close it, and the focus goes back.

use rune::{Align, Color, El, Side, col};

use super::Theme;
use super::theme::{radius, space};

/// Put it last in the window's root. `key` names it; `anchor` is the key of the control it
/// hangs from. In a low window it is only as tall as the room there, so give a long list inside
/// it `.scroll(..)`, `.shrink(1.0)` and `.min_h(0.0)`.
pub fn dropdown<S: 'static>(
    theme: &Theme,
    key: &str,
    anchor: &str,
    width: f32,
    dismiss: impl Fn(&mut S) + 'static,
    content: El,
) -> El {
    col()
        .key(key.to_owned())
        .w(width)
        .min_h(0.0)
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .shadow(
            8.0,
            28.0,
            Color::srgb_u8(0, 0, 0).alpha(if theme.dark { 0.5 } else { 0.18 }),
        )
        .role("dialog")
        .modal(true, dismiss)
        .child(content)
        .anchored_fit(anchor, Side::Bottom, Align::Start, space::XS)
}
