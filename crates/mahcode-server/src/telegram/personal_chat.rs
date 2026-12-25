//! What a paired person sends. There is one bot in the chat, so there is
//! nothing to choose: everything goes to it.

use super::Shared;
use super::api::Message;
use super::inbound::{Action, quoted, say};
use crate::db::Database;
use crate::db_bots::BotRecord;

pub(super) const HELP: &str = "This chat is with your mahcode personal assistant.\n\n\
• Just write.\n\
• /stop stops what it is doing.\n\
• Send photos and files, with or without a caption.\n\
• Its questions come with buttons.\n\
• Voice messages are turned into text on this computer.\n\n";
const HELP_VISIBLE: &str = "The owner of this mahcode can read the chat in the app.";
const HELP_PRIVATE: &str =
    "This chat is private: the owner of this mahcode can't see our messages in the app.";
const UNPAIRED: &str = "This chat is no longer paired, so nothing was sent.";

impl Shared {
    /// The bot the account in `chat_id` is paired to.
    pub(super) fn paired_bot(&self, db: &Database, chat_id: i64) -> Option<BotRecord> {
        let link = self.stored.links.values().find(|l| l.chat_id == chat_id)?;
        let bot = db.get_bot(link.bot_id.as_deref()?).ok().flatten()?;
        self.serves(db, &bot).then_some(bot)
    }

    pub(super) fn route_personal(
        &mut self,
        db: &Database,
        message: &Message,
        text: &str,
        files: bool,
    ) -> Vec<Action> {
        let chat_id = message.chat.id;
        let Some(bot) = self.paired_bot(db, chat_id) else {
            return say(chat_id, UNPAIRED);
        };
        let mut words = text.split_whitespace();
        let command = words.next().unwrap_or_default();
        let command = command.split_once('@').map_or(command, |(c, _)| c);
        match if files { "" } else { command } {
            // `/start <code>` is answered by the pairing.
            "/start" if words.next().is_some() => return Vec::new(),
            "/start" | "/help" | "/bots" => {
                let private = db.is_private_bot(&bot.id).unwrap_or(true);
                let owner = if private { HELP_PRIVATE } else { HELP_VISIBLE };
                return say(chat_id, format!("{HELP}{owner}"));
            }
            "/stop" => {
                return vec![Action::Stop {
                    chat_id,
                    bot_id: bot.id,
                }];
            }
            _ => {}
        }
        if let Some(replied) = message.reply_to_message.as_deref() {
            if !files
                && let Some(actions) = self.on_prompt_reply(db, chat_id, replied.message_id, text)
            {
                return actions;
            }
            return self.accept(chat_id, &bot, quoted(Some(replied), text));
        }
        if files {
            self.accept(chat_id, &bot, text.to_string())
        } else {
            self.answer_or_accept(chat_id, &bot, text)
        }
    }
}
