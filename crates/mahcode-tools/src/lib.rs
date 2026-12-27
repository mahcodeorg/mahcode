//! `mahcode-tools` — standard tooling suite for mahcode.
//!
//! Phase 2 delivers the core tool set (`read`, `write`, `edit`, `patch`,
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

pub mod edit;
pub mod document;
pub mod glob;
pub mod grep;
pub mod patch;
pub mod path;
mod process_group;
pub mod process_tree;
pub mod process_tools;
pub mod question;
pub mod read;
pub mod shell;
mod shell_background;
mod shell_capture;
#[cfg(all(test, unix))]
mod test_host;
pub mod todo;
pub mod write;
pub use edit::*;
pub use glob::*;
pub use grep::*;
pub use patch::*;
pub use path::*;
pub use question::*;
pub use read::*;
pub use process_tools::*;
pub use shell::*;
pub use todo::*;
pub use write::*;
