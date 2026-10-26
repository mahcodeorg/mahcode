//! `mahcode-tools` — Standard OpenCode-equivalent tooling suite for mahcode.
//!
//! Phase 2 delivers OpenCode's tool set (`read`, `write`, `edit`, `patch`,
//! `shell`, `glob`, `grep`, `todo`) on top of the `AsyncTool` contracts
//! defined in `mahcode-core`.
//!
//! Unit 2.1: `read` tool.
//! Unit 2.2: `write` tool.
//! Unit 2.3: `edit` tool.
//! Unit 2.4: `patch` tool.
//! Unit 2.5: `shell` tool.
//! Unit 2.6: `glob` and `grep` tools.
//! Unit 2.7: `todo` and `question` tools.

pub mod read;
pub mod write;
pub mod edit;
pub mod patch;
pub mod path;
pub mod shell;
pub mod glob;
pub mod grep;
pub mod todo;
pub mod question;
pub use read::*;
pub use write::*;
pub use edit::*;
pub use patch::*;
pub use path::*;
pub use shell::*;
pub use glob::*;
pub use grep::*;
pub use todo::*;
pub use question::*;
