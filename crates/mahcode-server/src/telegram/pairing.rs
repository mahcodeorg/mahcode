//! Invitations to personal bots: one single-use link per bot, one account per
//! bot and one bot per account. Kept in `state.json`, so a link survives a
//! restart.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::api::Update;
use super::poll::ReplyLimit;
use super::requests;
use super::status::qr_rows;
use super::store::{Invite, Link};
use super::{Shared, TelegramError, TelegramHandle, Timing};
use crate::db::Database;
use crate::db_bots::BotRecord;
use crate::personal::BotKind;

const BAD_INVITE: &str =
    "This invite link is not valid, was already used or has expired. Ask for a new one.";

fn personal_bot(db: &Database, bot_id: &str) -> Option<BotRecord> {
    db.get_bot(bot_id)
        .ok()
        .flatten()
        .filter(|bot| bot.kind == BotKind::Personal)
}

fn greeting(name: &str, private: bool) -> String {
    let owner = if private {
        "This chat is private: the owner of this mahcode can't see our messages in the app."
    } else {
        "The owner of this mahcode can read our chat in the app."
    };
    format!("Hi, I'm {name}. You're paired with me now, so just write here. {owner}")
}

impl Shared {
    /// The account paired to `bot_id`.
    fn paired(&self, bot_id: &str) -> Option<(i64, &Link)> {
        self.stored
            .links
            .iter()
            .find(|(_, link)| link.bot_id.as_deref() == Some(bot_id))
            .map(|(user, link)| (*user, link))
    }

    /// End `user_id`'s access: requests, waiting messages and history go too.
    fn drop_link(&mut self, user_id: i64) {
        let Some(link) = self.stored.links.remove(&user_id) else {
            return;
        };
        requests::retire(self, Some(link.chat_id));
        self.chat.forget_chat(link.chat_id);
        self.save_chat_logged();
        if self.problem.as_ref().is_some_and(|p| !p.receiving) {
            self.problem = None;
        }
    }
}

impl TelegramHandle {
    /// Make a new invitation for a personal bot, replacing an older one.
    pub(crate) fn invite(&self, db: &Database, bot_id: &str) -> Result<(), TelegramError> {
        personal_bot(db, bot_id).ok_or(TelegramError::NoSuchBot)?;
        let mut shared = self.lock();
        if !shared.connected() {
            return Err(TelegramError::NotConnected);
        }
        if !shared.stored.enabled {
            return Err(TelegramError::Disabled);
        }
        if shared.paired(bot_id).is_some() {
            return Err(TelegramError::BotPaired);
        }
        let ttl = shared.runtime()?.timing.invite_ttl;
        let mut bytes = [0_u8; 16];
        getrandom::getrandom(&mut bytes).map_err(std::io::Error::other)?;
        let invite = Invite {
            code: crate::relay_proto::ids::b64url(&bytes),
            expires_at: chrono::Utc::now().timestamp() + ttl.as_secs() as i64,
        };
        shared.stored.invites.insert(bot_id.to_string(), invite);
        shared.save()
    }

    pub(crate) fn cancel_invite(&self, bot_id: &str) -> Result<(), TelegramError> {
        let mut shared = self.lock();
        if shared.stored.invites.remove(bot_id).is_some() {
            shared.save()?;
        }
        Ok(())
    }

    pub(crate) fn unpair(&self, bot_id: &str) -> Result<(), TelegramError> {
        let mut shared = self.lock();
        let (user_id, _) = shared.paired(bot_id).ok_or(TelegramError::NotLinked)?;
        shared.drop_link(user_id);
        shared.save()
    }

    /// A deleted bot keeps neither its person nor its invitation.
    pub(crate) fn forget_bot(&self, bot_id: &str) {
        let mut shared = self.lock();
        let invited = shared.stored.invites.remove(bot_id).is_some();
        let paired = shared.paired(bot_id).map(|(user, _)| user);
        if let Some(user_id) = paired {
            shared.drop_link(user_id);
        }
        if (invited || paired.is_some())
            && let Err(error) = shared.save()
        {
            tracing::warn!(%error, "telegram: could not forget a deleted bot");
        }
    }

    /// Every personal bot with who it is paired to and its open invitation.
    pub(crate) fn bots_json(&self, db: &Database) -> Value {
        let bots = db.list_bots(None).unwrap_or_default();
        let shared = self.lock();
        let connected = shared.connected();
        let username = shared.stored.bot.as_ref().map(|b| b.username.clone());
        let now = chrono::Utc::now().timestamp();
        let list: Vec<Value> = bots
            .into_iter()
            .filter(|bot| bot.kind == BotKind::Personal)
            .map(|bot| {
                let paired = shared.paired(&bot.id).map(|(_, link)| {
                    json!({
                        "name": link.name,
                        "username": link.username,
                        "linked_at": link.linked_at,
                    })
                });
                let invite = shared
                    .stored
                    .invites
                    .get(&bot.id)
                    .filter(|i| connected && i.expires_at > now)
                    .zip(username.as_ref())
                    .map(|(invite, username)| {
                        let url = format!("https://t.me/{username}?start={}", invite.code);
                        json!({ "qr": qr_rows(&url), "url": url, "expires_at": invite.expires_at })
                    });
                json!({
                    "bot_id": bot.id,
                    "name": bot.name,
                    "icon": bot.icon,
                    "color": bot.color,
                    "paired": paired,
                    "invite": invite,
                })
            })
            .collect();
        Value::Array(list)
    }

    /// `/start <code>` on the personal bot. `None` means nothing to say here.
    pub(super) fn answer_invite(
        &self,
        generation: u64,
        limit: &mut ReplyLimit,
        timing: Timing,
        update: &Update,
    ) -> Option<(i64, String)> {
        let message = update.message.as_ref()?;
        let from = message.from.as_ref().filter(|from| !from.is_bot)?;
        if message.chat.kind != "private" {
            return None;
        }
        let db = self.app()?.db;
        let mut shared = self.lock();
        if shared.generation != generation {
            return None;
        }
        let chat_id = message.chat.id;
        let own = shared.stored.links.get(&from.id).map(|l| l.bot_id.clone());
        // Writing to the bot proves it is no longer blocked.
        if own.is_some() && shared.problem.as_ref().is_some_and(|p| p.code == "blocked") {
            shared.problem = None;
        }
        let paired_to = own
            .clone()
            .flatten()
            .and_then(|id| personal_bot(&db, &id));
        let mut words = message.text.as_deref()?.split_whitespace();
        let first = words.next()?;
        let command = first.split_once('@').map_or(first, |(command, _)| command);
        let code = words.next().filter(|_| command == "/start")?;
        if let Some(bot) = paired_to {
            return Some((
                chat_id,
                format!(
                    "This Telegram account is already paired with {}. Nothing was changed.",
                    bot.name
                ),
            ));
        }
        let now = chrono::Utc::now().timestamp();
        let invited: BTreeMap<&str, &Invite> = shared
            .stored
            .invites
            .iter()
            .filter(|(_, invite)| invite.expires_at > now)
            .map(|(bot, invite)| (bot.as_str(), invite))
            .collect();
        let bot = invited
            .into_iter()
            .find(|(_, invite)| invite.code == code)
            .and_then(|(id, _)| personal_bot(&db, id))
            .filter(|bot| shared.paired(&bot.id).is_none());
        let Some(bot) = bot else {
            return limit
                .allow(from.id, timing.reply_window)
                .then(|| (chat_id, BAD_INVITE.to_string()));
        };
        // A link left by a bot that is gone.
        if own.is_some() {
            shared.drop_link(from.id);
        }
        let link = Link {
            chat_id,
            name: from.display_name(),
            username: from.username.clone(),
            linked_at: now,
            bot_id: Some(bot.id.clone()),
        };
        shared.stored.links.insert(from.id, link);
        let used = shared.stored.invites.remove(&bot.id);
        if let Err(error) = shared.save() {
            tracing::warn!(%error, "telegram: could not save a pairing");
            shared.stored.links.remove(&from.id);
            if let Some(invite) = used {
                shared.stored.invites.insert(bot.id, invite);
            }
            return None;
        }
        let private = crate::privacy::switch::paired(&db, &bot.id, chat_id);
        Some((chat_id, greeting(&bot.name, private)))
    }
}
