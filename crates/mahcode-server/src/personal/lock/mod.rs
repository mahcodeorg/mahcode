//! The lock: a personal bot with "Files elsewhere on the computer" off reaches
//! nothing outside its own folder.
//!
//! - [`paths`]: which paths are inside, and folders too broad to lock to.
//! - [`landlock`]: the kernel holds file tools to the folder (symlink races).
//! - [`sandbox`]: commands run under bubblewrap without network.
//! - [`web`] / [`browser`]: only public http(s) addresses.
//! - [`attach`]: which files a path in a message may send to the model.
//! - [`tools`]: the wrappers around the file and command tools.
//! - [`mcp`]: the same tools for Claude Code, whose own are switched off.
//! - [`blocks`]: what was refused, and the notice to the owner.
//! - [`git`]: the daemon never runs git in a bot's folder.

pub(crate) mod attach;
pub(crate) mod blocks;
pub(crate) mod browser;
pub(crate) mod git;
pub(crate) mod landlock;
pub(crate) mod mcp;
pub(crate) mod paths;
pub(crate) mod sandbox;
pub(crate) mod tools;
pub(crate) mod web;

#[cfg(test)]
#[path = "browser_tests.rs"]
mod browser_tests;
#[cfg(test)]
#[path = "paths_tests.rs"]
mod paths_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
