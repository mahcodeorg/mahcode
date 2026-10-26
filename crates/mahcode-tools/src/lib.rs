//! `mahcode-tools` — Standard OpenCode-equivalent tooling suite for mahcode.
//!
//! Phase 2 delivers OpenCode's tool set (`read`, `write`, `edit`, `patch`,
//! `shell`, `glob`, `grep`, `todo`) on top of the `AsyncTool` contracts
//! defined in `mahcode-core`.
//!
//! Unit 2.1: `read` tool.

pub mod read;
pub use read::*;
