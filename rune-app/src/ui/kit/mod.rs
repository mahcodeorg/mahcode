//! Reusable parts. They take plain data and callbacks and know nothing about bots, chats or the
//! app's state, so another screen can use them unchanged.

pub mod avatar;
mod basics;
mod card;
mod composer;
mod disclosure;
mod fold;
pub mod icons;
mod markdown;
mod notice;
mod theme;

pub use basics::{badge, button, centered_note, chip, dot, focusable, icon_button, status};
pub use card::{Card, card_title, clamped, footer, stamp};
pub use composer::{Field, branch_label, field, model_label, panel, send_button, stop_button};
pub use disclosure::{Disclosure, code_block};
pub use fold::{divider, fold_line, meta_line, progress};
pub use markdown::{Prose, markdown};
pub use notice::{ask_card, banner, delivery_line, jump_button, link_button};
pub use theme::{Shades, Theme, Tone, radius, size, space};
