//! "Private chat": the owner hides a personal bot's chat from themselves.
//!
//! The text stays in the database as before; it is only not handed to the apps
//! and to other personal bots. Project Bots, plain sessions and the MCP tools
//! they use keep seeing everything.
//!
//! - [`gate`] sits in front of every HTTP route ([`gate::ROUTES`] lists them),
//! - [`events`] filters every message of the app's WebSocket,
//! - [`tools`] limits what other personal bots get from mahcode's tools,
//! - [`switch`] turns the setting on and off and tells the paired person.

pub(crate) mod events;
pub(crate) mod gate;
mod redact;
pub(crate) mod store;
pub(crate) mod switch;
pub(crate) mod tools;
mod view;

pub(crate) use view::Hidden;

/// What the apps show in place of the chat.
pub(crate) const PLACEHOLDER: &str = "This bot is private";

#[cfg(test)]
#[path = "gate_tests.rs"]
mod gate_tests;
