//! What is held of the answers: per thing read, the last good data, the last error and whether a
//! read is under way. [`Store::apply`] is the one way fresh data gets in, so live events can use
//! it too.

use std::collections::HashMap;

use super::api::{Data, Want};
use super::quota::keep_last_good;
use super::types::{
    Automation, Blocked, BotContext, MailboxInfo, McpServer, Model, Quota, Session, Telegram,
    UtilityModels,
};

#[derive(Debug, Default)]
pub struct Entry {
    pub data: Option<Data>,
    /// The last read failed; `data` still holds the one before it.
    pub error: Option<String>,
    pub loading: bool,
}

#[derive(Default)]
pub struct Store {
    entries: HashMap<Want, Entry>,
}

/// A section as the view sees it.
pub struct Section<'a, T: ?Sized> {
    pub data: Option<&'a T>,
    pub error: Option<&'a str>,
    pub loading: bool,
}

macro_rules! sections {
    ($($name:ident($($arg:ident)?) -> $kind:ident: $type:ty = $want:expr;)*) => {
        $(pub fn $name(&self, $($arg: &str)?) -> Section<'_, $type> {
            let entry = self.entries.get(&$want);
            Section {
                data: entry.and_then(|e| match &e.data {
                    Some(Data::$kind(value)) => {
                        let value: &$type = value;
                        Some(value)
                    }
                    _ => None,
                }),
                error: entry.and_then(|e| e.error.as_deref()),
                loading: entry.is_some_and(|e| e.loading),
            }
        })*
    };
}

impl Store {
    sections! {
        sessions() -> Sessions: [Session] = Want::Sessions;
        models() -> Models: [Model] = Want::Models;
        utility() -> Utility: UtilityModels = Want::Utility;
        telegram() -> Telegram: Telegram = Want::Telegram;
        schedules(bot) -> Schedules: [Automation] = Want::Schedules(bot.to_owned());
        context(bot) -> Context: BotContext = Want::Context(bot.to_owned());
        mailbox(bot) -> Mailbox: MailboxInfo = Want::Mailbox(bot.to_owned());
        blocked(bot) -> Blocked: [Blocked] = Want::Blocked(bot.to_owned());
    }

    fn with_session_mut(&mut self, session_id: &str, f: impl FnOnce(&mut Session)) -> bool {
        let Some(entry) = self.entries.get_mut(&Want::Sessions) else {
            return false;
        };
        let Some(Data::Sessions(list)) = &mut entry.data else {
            return false;
        };
        if let Some(session) = list.iter_mut().find(|s| s.id == session_id) {
            f(session);
            return true;
        }
        false
    }

    pub fn set_session_pinned_at(&mut self, session_id: &str, pinned_at: Option<String>) -> bool {
        self.with_session_mut(session_id, |s| s.pinned_at = pinned_at)
    }

    pub fn set_session_title(&mut self, session_id: &str, title: Option<String>) -> bool {
        self.with_session_mut(session_id, |s| s.title = title)
    }

    pub fn set_session_archived_at(
        &mut self,
        session_id: &str,
        archived_at: Option<String>,
    ) -> bool {
        self.with_session_mut(session_id, |s| s.archived_at = archived_at)
    }

    pub fn set_session_workspace_id(
        &mut self,
        session_id: &str,
        workspace_id: Option<String>,
    ) -> bool {
        self.with_session_mut(session_id, |s| s.workspace_id = workspace_id)
    }

    pub fn set_session_unread(
        &mut self,
        session_id: &str,
        unread: bool,
        marked_unread: Option<bool>,
    ) -> bool {
        self.with_session_mut(session_id, |s| {
            s.unread = unread;
            s.marked_unread = marked_unread;
        })
    }

    pub fn upsert_session(&mut self, session: Session) {
        let entry = self.entries.entry(Want::Sessions.key()).or_default();
        match &mut entry.data {
            Some(Data::Sessions(list)) => {
                if let Some(existing) = list.iter_mut().find(|s| s.id == session.id) {
                    *existing = session;
                } else {
                    list.push(session);
                }
            }
            _ => {
                entry.data = Some(Data::Sessions(vec![session]));
            }
        }
    }

    pub fn mcp(&self, session: &str) -> Section<'_, [McpServer]> {
        let entry = self.entries.get(&mcp_key(session));
        Section {
            data: entry.and_then(|e| match &e.data {
                Some(Data::Mcp(list)) => Some(list.as_slice()),
                _ => None,
            }),
            error: entry.and_then(|e| e.error.as_deref()),
            loading: entry.is_some_and(|e| e.loading),
        }
    }

    pub fn quota(&self, key: &Want) -> Section<'_, Quota> {
        let entry = self.entries.get(&key.key());
        Section {
            data: entry.and_then(|e| match &e.data {
                Some(Data::Quota(quota)) => Some(quota),
                _ => None,
            }),
            error: entry.and_then(|e| e.error.as_deref()),
            loading: entry.is_some_and(|e| e.loading),
        }
    }

    pub fn session(&self, id: &str) -> Option<&Session> {
        self.sessions().data?.iter().find(|s| s.id == id)
    }

    pub fn session_mut(&mut self, id: &str) -> Option<&mut Session> {
        let entry = self.entries.get_mut(&Want::Sessions.key())?;
        let Some(Data::Sessions(list)) = entry.data.as_mut() else {
            return None;
        };
        list.iter_mut().find(|s| s.id == id)
    }

    /// The sessions a bot manages: running ones first, then the latest changed.
    pub fn managed(&self, owner: &str) -> Vec<&Session> {
        let mut list: Vec<&Session> = self
            .sessions()
            .data
            .unwrap_or_default()
            .iter()
            .filter(|s| s.owner_session_id.as_deref() == Some(owner) && s.archived_at.is_none())
            .collect();
        let updated = |s: &Session| {
            let stamp = if s.updated_at.is_empty() {
                &s.created_at
            } else {
                &s.updated_at
            };
            super::text::parse_time(stamp)
        };
        list.sort_by_cached_key(|s| std::cmp::Reverse((s.running(), updated(s))));
        list
    }

    pub fn loading(&mut self, want: &Want) {
        self.entries.entry(want.key()).or_default().loading = true;
    }

    pub fn apply(&mut self, want: &Want, result: Result<Data, String>) {
        let entry = self.entries.entry(want.key()).or_default();
        entry.loading = false;
        match result {
            Ok(Data::Quota(next)) => {
                let previous = match &entry.data {
                    Some(Data::Quota(quota)) => Some(quota),
                    _ => None,
                };
                entry.data = Some(Data::Quota(keep_last_good(previous, next)));
                entry.error = None;
            }
            Ok(data) => {
                entry.data = Some(data);
                entry.error = None;
            }
            Err(error) => {
                // A meter that has figures stays, marked as old.
                if let Some(Data::Quota(quota)) = &mut entry.data {
                    quota.stale = true;
                }
                entry.error = Some(error);
            }
        }
    }

    /// Drops a deleted session without waiting for the next read.
    pub fn remove_session(&mut self, id: &str) {
        if let Some(Entry {
            data: Some(Data::Sessions(list)),
            ..
        }) = self.entries.get_mut(&Want::Sessions)
        {
            list.retain(|s| s.id != id);
        }
    }
}

fn mcp_key(session: &str) -> Want {
    Want::Mcp {
        session: session.to_owned(),
        mode: super::api::McpMode::Cached,
    }
}
