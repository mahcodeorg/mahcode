//! Data model and daemon access. Nothing here may depend on the UI framework.

pub mod api;
pub mod cards;
pub mod mail;
pub mod overview;
pub mod rows;
pub mod sidebar;
pub mod source;
pub mod transcript;
pub mod types;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod rows_tests;
#[cfg(test)]
mod transcript_tests;
