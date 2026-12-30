//! The window's frame: the rail and header bar of a wide window, and the drawer, swipes and
//! chat header of a phone. The left menu and the chat sit inside it.

pub mod chat_bar;
pub mod drawer;
pub mod footer;
pub mod header_bar;
pub mod phone_header;
pub mod pinned_strip;
pub mod rail;
pub mod swipe;

#[cfg(test)]
mod swipe_tests;

pub use drawer::Drawer;
