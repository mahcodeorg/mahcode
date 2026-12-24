//! Telegram files under `<data_dir>/telegram/` (directory 0700, files 0600).
//!
//! The token lives in its own file. Neither file is part of the database or
//! the synced UI state.

use std::collections::BTreeMap;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::chat_store::ChatData;

/// The connected bot, as reported by `getMe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BotInfo {
    pub id: i64,
    pub name: String,
    pub username: String,
}

/// A linked Telegram account; the map key is the Telegram user id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Link {
    pub chat_id: i64,
    pub name: String,
    #[serde(default)]
    pub username: Option<String>,
    pub linked_at: i64,
    /// The one personal bot this account is paired to; `None` on the system bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
}

/// A single-use invitation to a personal bot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Invite {
    pub code: String,
    pub expires_at: i64,
}

/// `state.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub enabled: bool,
    pub bot: Option<BotInfo>,
    pub links: BTreeMap<i64, Link>,
    /// Next `getUpdates` offset, valid for `offset_bot_id` only.
    pub offset: i64,
    pub offset_bot_id: Option<i64>,
    /// Open invitations by personal bot id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub invites: BTreeMap<String, Invite>,
}

#[derive(Clone, Debug)]
pub(crate) struct TelegramFiles {
    dir: PathBuf,
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

impl TelegramFiles {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The daemon's data directory, which holds this one.
    pub fn data_dir(&self) -> Option<&Path> {
        self.dir.parent()
    }

    fn ensure_dir(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    pub fn token(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.join("token")).ok()?;
        let token = text.trim().to_string();
        (!token.is_empty()).then_some(token)
    }

    pub fn save_token(&self, token: &str) -> io::Result<()> {
        self.ensure_dir()?;
        write_private(&self.dir.join("token"), token.as_bytes())
    }

    pub fn remove_token(&self) -> io::Result<()> {
        match std::fs::remove_file(self.dir.join("token")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    pub fn state(&self) -> Stored {
        std::fs::read(self.dir.join("state.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save_state(&self, state: &Stored) -> io::Result<()> {
        self.ensure_dir()?;
        let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
        write_private(&self.dir.join("state.json"), &json)
    }

    pub fn chat(&self) -> ChatData {
        std::fs::read(self.dir.join("chat.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save_chat(&self, chat: &ChatData) -> io::Result<()> {
        self.ensure_dir()?;
        let json = serde_json::to_vec(chat).map_err(io::Error::other)?;
        write_private(&self.dir.join("chat.json"), &json)
    }
}
