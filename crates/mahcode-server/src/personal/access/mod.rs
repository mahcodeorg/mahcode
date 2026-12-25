//! Folders outside its own that the owner lets a locked personal bot use.
//!
//! The bot asks with `request_access`; only the owner answers, in the app or on
//! Telegram. There is no tool for approving, listing or changing access.
//!
//! - [`store`]: the folders, the requests and where requests are sent.
//! - [`folders`]: what can be shared and what applies right now.
//! - [`requests`]: asking and answering, with the limits against flooding.
//! - [`tool`] is `request_access`.
//! - [`deliver`]: tells the bot the answer, as a new turn of its chat.
//! - [`routes`]: the app's side.
//!
//! The lock ([`super::lock`]) enforces them; Telegram's messages are in
//! `telegram/access.rs`.

pub(crate) mod deliver;
pub(crate) mod folders;
pub(crate) mod requests;
pub(crate) mod routes;
pub(crate) mod store;
pub(crate) mod tool;

pub(crate) use folders::Shared;

use mahcode_core::SystemEvent;

use crate::AppState;
use crate::db_bots::BotRecord;

/// Make the apps (and the Telegram watcher) reload this bot's access.
pub(crate) fn announce(state: &AppState, bot: &BotRecord) {
    let _ = state.event_bus.publish(SystemEvent::BotAccessChanged {
        session_id: bot.session_id,
        bot_id: bot.id.clone(),
    });
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
