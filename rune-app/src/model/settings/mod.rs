//! Bot preferences model: draft state, dirty tracking, validation, minimal PATCH bodies,
//! schedule builder, and HTTP requests off the UI thread.

pub mod api;
pub mod devices;
pub mod draft;
pub mod mcp;
pub mod memory;
pub mod memory_api;
pub mod quota;
pub mod schedule;
pub mod speech;
pub mod telegram;
pub mod types;
pub mod worker;
pub mod zoned;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod draft_tests;
#[cfg(test)]
mod memory_tests;
#[cfg(test)]
mod schedule_tests;

pub use draft::BotDraft;
pub use types::SettingsPage;
