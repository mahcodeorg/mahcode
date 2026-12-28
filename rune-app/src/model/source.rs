//! Where the app reads from: the daemon, or a folder of saved responses (`--fixtures`), which
//! keeps development and screenshots off the live daemon.
//!
//! A fixtures folder holds `bots.json`, and per chat `m_<session id>.json` (the whole page, or
//! several pages' worth, oldest first) with an optional `m_<session id>.more` holding `true`.

use std::path::PathBuf;

use super::api::{self, Client, PAGE_SIZE};
use super::types::{AccessRequest, Bot, Page};

#[derive(Clone)]
pub enum Source {
    Daemon(Client),
    Fixtures(PathBuf),
}

impl Source {
    /// What an error message calls this source.
    pub fn name(&self) -> String {
        match self {
            Source::Daemon(client) => client.base().to_owned(),
            Source::Fixtures(dir) => dir.display().to_string(),
        }
    }

    pub fn bots(&self) -> Result<Vec<Bot>, String> {
        match self {
            Source::Daemon(client) => client.bots(),
            Source::Fixtures(dir) => {
                let path = dir.join("bots.json");
                let body = std::fs::read_to_string(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                api::parse_bots(&body)
            }
        }
    }

    pub fn access(&self, bot_id: &str) -> Result<Vec<AccessRequest>, String> {
        match self {
            Source::Daemon(client) => client.access(bot_id),
            Source::Fixtures(dir) => {
                match std::fs::read_to_string(dir.join(format!("access_{bot_id}.json"))) {
                    Ok(body) => api::parse_access(&body),
                    Err(_) => Ok(Vec::new()),
                }
            }
        }
    }

    pub fn messages(&self, session_id: &str, before: Option<&str>) -> Result<Page, String> {
        match self {
            Source::Daemon(client) => client.messages(session_id, before),
            Source::Fixtures(dir) => {
                let path = dir.join(format!("m_{session_id}.json"));
                let Ok(body) = std::fs::read_to_string(&path) else {
                    return Ok(Page::default());
                };
                let mut messages = api::parse_messages(&body)?;
                let end = match before {
                    Some(id) => messages.iter().position(|m| m.id == id).unwrap_or(0),
                    None => messages.len(),
                };
                let start = end.saturating_sub(PAGE_SIZE);
                let more = std::fs::read_to_string(dir.join(format!("m_{session_id}.more")))
                    .is_ok_and(|s| s.trim() == "true");
                // A saved "more" says older messages exist on the daemon, not in this file.
                let has_more = start > 0 || (before.is_none() && more);
                messages.truncate(end);
                messages.drain(..start);
                Ok(Page { messages, has_more })
            }
        }
    }
}
