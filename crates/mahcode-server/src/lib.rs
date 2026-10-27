//! # `mahcode-server`
//!
//! Persistence layer for the `mahcode` agent harness.
//!
//! This crate delivers the centralized SQLite persistence engine
//! ([`Database`]) — durable WAL-mode storage for projects, sessions,
//! transcripts (messages + thinking traces + token usage), tool
//! invocations, and overseer execution records — plus the structured
//! [`ServerError`] type every server-layer failure funnels through.
//!
//! Future units add the Axum HTTP/WebSocket daemon and the embedded MCP
//! debugger on top of this persistence layer.

pub mod db;
pub mod error;
pub mod transcript;

pub use db::{
    Database, MessageRecord, OverseerRunRecord, ProjectRecord, SessionRecord, ToolCallRecord,
};
pub use error::ServerError;
pub use transcript::{TranscriptEntry, TranscriptManager};

#[cfg(test)]
mod lib_tests;
#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod transcript_tests;
