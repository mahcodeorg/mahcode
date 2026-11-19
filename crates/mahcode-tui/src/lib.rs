//! # `mahcode-tui`
//!
//! The terminal TUI client for the `mahcode` agent harness.
//!
//! This crate provides:
//! - [`TuiTheme`] — the OpenCode-inspired terminal dark theme with semantic
//!   palette and [`ratatui::style::Style`] helpers (`theme` module).
//! - [`EventHandler`] — Crossterm event polling (keys, mouse, resize, tick)
//!   with clean shutdown on drop (`event` module).
//! - [`TerminalGuard`] — RAII raw mode + alternate screen (`terminal` module).
//! - [`MarkdownRenderer`] — Markdown rendering with Syntect syntax
//!   highlighting (`markdown` module).
//! - [`TuiError`] — error type for the TUI layer (`error` module).
//! - [`TuiWsClient`] / [`TuiWsSender`] — WebSocket client streaming daemon
//!   events into the TUI (`client` module).
//! - Interactive widgets — [`ThinkingWidget`], [`ToolCardWidget`],
//!   [`TranscriptWidget`], [`InputWidget`] (`widgets` module).
//!
//! It is the 6th crate in the `mahcode` workspace, sitting on top of
//! `mahcode-core` and talking to the `mahcode-server` WebSocket API.

pub mod error;
pub use error::*;

pub mod event;
pub use event::*;

pub mod terminal;
pub use terminal::*;

pub mod theme;
pub use theme::*;

pub mod markdown;
pub use markdown::*;

pub mod client;
pub use client::{
    TuiWsClient, TuiWsError, TuiWsSender, WsClientConfig, WsCommand, WsServerMessage,
};

pub mod widgets;
pub use widgets::*;

pub mod layout;
pub use layout::{LayoutAreas, layout, modal_rect};

pub mod modals;
pub use modals::{
    ModalWidget, PermissionPromptState, QuestionMode, QuestionOption, QuestionState, TuiModal,
};
pub mod handoff_modal;
pub use handoff_modal::HandoffModalState;

pub mod integration_config;
pub use integration_config::*;

pub mod app;
pub use app::{
    AbortState, App, ChildSummaryMetadata, QueuedMessage, SidePanelMode, SubagentInfo,
};

pub mod clipboard;
pub use clipboard::ClipboardError;

pub mod render;

pub mod telemetry;
pub use telemetry::McpStatusRow;
pub mod telemetry_quota;
pub use telemetry_quota::{QuotaBucketDisplay, QuotaDisplay, QuotaGroupDisplay};

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

#[cfg(test)]
#[path = "client_tests.rs"]
mod client_tests;
#[cfg(test)]
#[path = "client_wire_tests.rs"]
mod client_wire_tests;
