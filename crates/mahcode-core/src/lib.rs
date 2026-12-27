//! # `mahcode-core`
//!
//! Canonical protocols, domain models, event bus, async tool traits, and
//! lifecycle hook contracts shared by every `mahcode` crate.
//!
//! `mahcode-core` is the foundation layer of the `mahcode` agent harness. It is
//! intentionally dependency-lean and defines only the shared contracts that
//! every other crate consumes:
//!
//! - `mahcode-tools`   – standard tool implementations
//! - `mahcode-agent`   – session runner loop and subagent manager
//! - `mahcode-provider`– unified LLM client with SSE streaming
//! - `mahcode-server`  – Axum daemon, SQLite persistence, embedded MCP server
//! - `mahcode-tui`     – terminal client over WebSocket
//! - `mahcode-cli`     – CLI entry point, config, daemon auto-spawn
//!
//! ## Module roadmap (one module per Phase 1 work unit)
//!
//! - Unit 1.2: `model` — `SessionId`, `MessageId`, `Role`, `Message`,
//!   `Session`, `ToolCall`, `ToolResult`.
//! - Unit 1.3: `event` — `SystemEvent` and the `tokio::sync::broadcast`
//!   backed `EventBus`.
//! - Unit 1.4: `tool` — `AsyncTool` trait, `ToolContext`, `ToolRegistry`.
//! - Unit 1.5: `hook` — `HookEvent`, `HookDecision`, `HookRegistry`.

/// Crate version, mirrored from `Cargo.toml` at build time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod model;
pub use model::*;

pub mod event;
pub mod summary_progress;
pub use event::*;

pub mod tool;
pub mod tool_deferral;
pub use tool::*;

pub mod process;
pub use process::{BackgroundProcess, ProcessEngine, ProcessHost, ProcessStatus};

pub mod hook;
pub use hook::*;

pub mod mentions;
pub use mentions::{SkillMention, active_skill_mention, skill_name_is_safe};

#[cfg(test)]
mod lib_tests;

pub mod env_scrub;
pub use env_scrub::ScrubSensitiveEnv;

pub mod release;
pub mod platform;
pub mod secrets;
pub mod stored_output;

pub mod browser;
pub use browser::BrowserSettings;
