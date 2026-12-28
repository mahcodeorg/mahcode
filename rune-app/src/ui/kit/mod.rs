//! Reusable parts. They take plain data and callbacks and know nothing about bots, chats or the
//! app's state, so another screen can use them unchanged.

pub mod avatar;
mod basics;
mod card;
mod disclosure;
mod fold;
pub mod icons;
mod markdown;
mod theme;

pub use basics::{badge, button, centered_note, chip, dot, focusable, icon_button, status};
pub use card::{Card, card_title, clamped, footer, stamp};
pub use disclosure::{Disclosure, code_block};
pub use fold::{divider, fold_line, meta_line, progress};
pub use markdown::{Prose, markdown};
pub use theme::{Shades, Theme, Tone, radius, size, space};
