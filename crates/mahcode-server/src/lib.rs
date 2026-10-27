//! # `mahcode-server`
//!
//! Persistence layer and HTTP API for the `mahcode` agent harness.
//!
//! This crate delivers the centralized SQLite persistence engine
//! ([`Database`]) — durable WAL-mode storage for projects, sessions,
//! transcripts (messages + thinking traces + token usage), tool
//! invocations, and overseer execution records — plus the structured
//! [`ServerError`] type every server-layer failure funnels through.
//!
//! On top of persistence, this crate exposes an Axum HTTP router
//! ([`build_router`]) serving REST endpoints for projects, sessions,
//! messages, JSONL transcripts, session cancellation, overseer runs, and
//! the model/agent registry, driven by shared [`AppState`].
//!
//! Future units add the WebSocket daemon and the embedded MCP debugger.

pub mod assets;
pub mod db;
pub mod daemon;
pub mod error;
pub mod mcp;
pub mod routes;
pub mod transcript;
pub mod ws;

pub use db::{
    Database, MessageRecord, OverseerRunRecord, ProjectRecord, SessionRecord, ToolCallRecord,
};
pub use daemon::{DaemonConfig, PidFile, start_server};
pub use error::ServerError;
pub use mcp::{handle_mcp_request, mcp_handler, JsonRpcRequest, JsonRpcResponse};
pub use routes::{AppState, build_router};
pub use transcript::{TranscriptEntry, TranscriptManager};
pub use ws::{ClientCommand, ServerMessage, ws_handler};

#[cfg(test)]
mod assets_tests;
#[cfg(test)]
mod daemon_tests;
#[cfg(test)]
mod lib_tests;
#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod mcp_tests;
#[cfg(test)]
mod routes_tests;
#[cfg(test)]
mod transcript_tests;
#[cfg(test)]
mod ws_tests;
