//! Data model and daemon access. Nothing here may depend on the UI framework.

pub mod api;
pub mod source;
pub mod transcript;
pub mod types;

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod transcript_tests;
