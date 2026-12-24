//! The two Telegram bots and who each may talk to.
//!
//! The system bot serves Project Bots and every linked account. The personal
//! bot serves personal bots, each with the one account paired to it. All
//! sending goes through [`Shared::recipients`], so a bot's words can only
//! reach its own people.

use std::sync::{Arc, OnceLock, Weak};

use super::{Inner, Shared, TelegramHandle};
use crate::db::Database;
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes::AppState;

/// Directory of the personal Telegram bot, beside the system bot's.
pub(super) const PERSONAL_DIR: &str = "telegram-personal";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    System,
    Personal,
}

impl Role {
    pub(super) fn serves_kind(self, kind: BotKind) -> bool {
        kind == match self {
            Self::System => BotKind::Project,
            Self::Personal => BotKind::Personal,
        }
    }
}

impl Default for TelegramHandle {
    /// The system bot's handle, with the personal one beside it.
    fn default() -> Self {
        let ops = Arc::new(tokio::sync::Mutex::new(()));
        let system = Self {
            inner: Arc::new(Inner::new(Role::System, ops.clone())),
        };
        let personal = Self {
            inner: Arc::new(Inner::new(Role::Personal, ops)),
        };
        let _ = personal.inner.system.set(Arc::downgrade(&system.inner));
        let _ = system.inner.personal.set(personal);
        system
    }
}

impl Inner {
    fn new(role: Role, ops: Arc<tokio::sync::Mutex<()>>) -> Self {
        Self {
            shared: std::sync::Mutex::new(Shared {
                role,
                ..Shared::default()
            }),
            ops,
            send_order: Default::default(),
            delivery_order: Default::default(),
            personal: OnceLock::new(),
            system: OnceLock::new(),
        }
    }
}

impl TelegramHandle {
    pub(super) fn role(&self) -> Role {
        self.lock().role
    }

    /// The personal bot's handle (itself when called on it).
    pub(crate) fn personal(&self) -> Self {
        self.inner.personal.get().unwrap_or(self).clone()
    }

    /// The other of the two bots.
    pub(super) fn other(&self) -> Option<Self> {
        if let Some(personal) = self.inner.personal.get() {
            return Some(personal.clone());
        }
        let inner = self.inner.system.get().and_then(Weak::upgrade)?;
        Some(Self { inner })
    }

    /// The handle that serves bots of `bot`'s kind.
    pub(crate) fn for_bot(state: &AppState, bot: &BotRecord) -> Option<Self> {
        let system = Self::for_state(state)?;
        Some(match bot.kind {
            BotKind::Project => system,
            BotKind::Personal => system.personal(),
        })
    }

    /// Whether the bot may use this Telegram bot at all.
    pub(super) fn serves(&self, db: &Database, bot: &BotRecord) -> bool {
        self.lock().serves(db, bot)
    }

    /// Whether `bot` and this chat may still talk to each other.
    pub(super) fn allowed(&self, db: &Database, bot: &BotRecord, chat_id: i64) -> bool {
        let shared = self.lock();
        shared.serves(db, bot) && shared.recipients(bot).contains(&chat_id)
    }
}

impl Shared {
    /// The only chats `bot` may ever be heard in.
    pub(super) fn recipients(&self, bot: &BotRecord) -> Vec<i64> {
        if !self.role.serves_kind(bot.kind) {
            return Vec::new();
        }
        self.stored
            .links
            .values()
            .filter(|link| match self.role {
                Role::System => link.bot_id.is_none(),
                Role::Personal => link.bot_id.as_deref() == Some(bot.id.as_str()),
            })
            .map(|link| link.chat_id)
            .collect()
    }

    /// A Project Bot with Telegram switched on, or a paired personal bot.
    pub(super) fn serves(&self, db: &Database, bot: &BotRecord) -> bool {
        match self.role {
            Role::System => {
                self.role.serves_kind(bot.kind)
                    && db.bot_telegram(&bot.id).is_ok_and(|s| s.enabled)
            }
            Role::Personal => !self.recipients(bot).is_empty(),
        }
    }

    /// [`Self::serves`] for a stored bot id.
    pub(super) fn serves_id(&self, db: &Database, bot_id: &str) -> bool {
        db.get_bot(bot_id)
            .ok()
            .flatten()
            .is_some_and(|bot| self.serves(db, &bot))
    }
}
