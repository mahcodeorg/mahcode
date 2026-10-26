//! `mahcode-tools` — Standard OpenCode-equivalent tooling suite for mahcode.
//!
//! Phase 2 delivers OpenCode's tool set (`read`, `write`, `edit`, `patch`,
//! `shell`, `glob`, `grep`, `todo`) on top of the `AsyncTool` contracts
//! defined in `mahcode-core`.
//!
//! Unit 2.1: `read` tool.
//! Unit 2.2: `write` tool.
//! Unit 2.3: `edit` tool.

pub mod read;
pub mod write;
pub mod edit;
pub use read::*;
pub use write::*;
pub use edit::*;
