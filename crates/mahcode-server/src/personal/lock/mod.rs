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

use crate::dispatch_external::ExternalEngineKind;

/// Why a locked bot cannot run on `engine` at all: it has tools there that
/// nothing on our side can confine.
pub(crate) fn engine_refusal(engine: ExternalEngineKind) -> Option<&'static str> {
    match engine {
        ExternalEngineKind::ClaudeCode => None,
        ExternalEngineKind::Codex => Some(
            "A locked bot can't use Codex: Codex can read any file on this computer. Choose an API model or Claude Code for this bot, or unlock it in its settings.",
        ),
        ExternalEngineKind::Antigravity => Some(
            "A locked bot can't use Antigravity: mahcode can't verify that Antigravity's own tools stay in the folder. Choose an API model or Claude Code for this bot, or unlock it in its settings.",
        ),
    }
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod browser_tests;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
