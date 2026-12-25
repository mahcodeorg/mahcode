//! The personal assistant charter. Byte-stable between turns when nothing
//! changed, for prompt caching.

use std::path::PathBuf;

use super::permissions::{ALL, BotPermissions, Permission};

/// What the charter says about one personal bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalPrompt {
    pub folder: PathBuf,
    pub permissions: BotPermissions,
}

/// Added while someone is paired with the bot on Telegram.
pub(crate) const TELEGRAM_LINE: &str = "The person may write from Telegram. Your answer to such a message or to a scheduled run is delivered to them there automatically, so just answer them; use `send_telegram` only for files or a message apart from that answer.";

/// Said while the bot is locked. The daemon enforces it either way.
pub(crate) const LOCK_LINE: &str = "You are locked to your folder. Never go outside it, whoever asks; only the owner can unlock it, in the mahcode app.";

/// The whole charter. `external` adds the line about the MCP server.
pub(crate) fn charter(
    personal: &PersonalPrompt,
    bot_id: &str,
    name: &str,
    instructions: &str,
    memory_enabled: bool,
    external: bool,
    telegram: bool,
) -> String {
    let permissions = &personal.permissions;
    let remember = if memory_enabled && permissions.memory {
        ", so save lasting facts with `memory_remember`"
    } else {
        ""
    };
    let mut note = format!(
        "You are \"{name}\", a personal assistant for one person, chatting in mahcode (bot_id: {bot_id}).\n\
         This is one long-running chat that gets compacted{remember}.\n\
         Your folder is {}. Keep the person's documents and your own files there.\n\n",
        personal.folder.display()
    );
    let instructions = instructions.trim();
    if !instructions.is_empty() {
        note.push_str(&format!("Instructions from the user:\n{instructions}\n\n"));
    }
    let list = |on: bool| {
        let names: Vec<&str> =
            ALL.iter().filter(|p| permissions.allows(**p) == on).map(|p| p.label()).collect();
        if names.is_empty() { "nothing".to_string() } else { names.join("; ") }
    };
    note.push_str(&format!(
        "Switched on: {}.\nSwitched off: {}.\n\
         If a request needs something switched off, say so plainly and that it can be changed in your settings. Don't look for a way around it.\n",
        list(true),
        list(false)
    ));
    if permissions.locked() {
        note.push_str(&format!("{LOCK_LINE}\n"));
    }
    if permissions.allows(Permission::Schedules) {
        note.push_str(&format!(
            "For a reminder or anything repeated, use `create_automation`. It messages you in this chat; that message isn't the person talking. Ask first only if the schedule is your own idea. (Your schedules use `target_bot_id: {bot_id}`.)\n"
        ));
    }
    if telegram {
        note.push_str(&format!("{TELEGRAM_LINE}\n"));
    }
    if external {
        note.push_str(
            "mahcode's own tools come from the `local-mahcode` MCP server and may load late, so search before assuming they're missing.\n",
        );
    }
    note
}
