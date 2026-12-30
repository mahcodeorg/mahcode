//! What the guide remembers across a restart, one file per server (the web's
//! `mahcode.setup.v1.<server id>`). It never holds a sign-in code or link.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use super::rules::ChoiceId;
use crate::model::store;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderKind {
    #[default]
    New,
    Existing,
}

/// The project already made for this folder, so a second try reuses it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub key: String,
    pub id: String,
}

/// A saved `null` is a choice of its own (cleared), unlike a missing field (untouched).
fn cleared<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(de).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Draft {
    pub step: u8,
    pub choice: Option<ChoiceId>,
    pub model: Option<String>,
    /// Utility model picks; `None` means untouched, so the saved one shows.
    #[serde(deserialize_with = "cleared", skip_serializing_if = "Option::is_none")]
    pub general: Option<Option<String>>,
    #[serde(deserialize_with = "cleared", skip_serializing_if = "Option::is_none")]
    pub private: Option<Option<String>>,
    /// The Private one follows the General one.
    pub same: bool,
    /// Whether new personal bots use the Private one.
    pub personal_private: bool,
    pub name: String,
    pub icon: String,
    pub purpose: String,
    pub folder: FolderKind,
    pub path: String,
    pub personal: bool,
    pub project: Option<Made>,
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            step: 0,
            choice: None,
            model: None,
            general: None,
            private: None,
            same: false,
            personal_private: true,
            name: String::new(),
            icon: "avatar:200".to_owned(),
            purpose: String::new(),
            folder: FolderKind::New,
            path: String::new(),
            personal: false,
            project: None,
        }
    }
}

/// The draft's file for the server `id` in `dir`.
pub fn path_in(dir: &Path, id: &str) -> PathBuf {
    let name: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    dir.join(format!("setup-{name}.json"))
}

pub fn load(path: &Path) -> Draft {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or_default()
}

/// `None` drops it. A failed write only loses the convenience of picking up where it was left.
pub fn save(path: &Path, draft: Option<&Draft>) {
    let _ = match draft {
        Some(draft) => serde_json::to_vec(draft)
            .map_err(std::io::Error::from)
            .and_then(|bytes| store::write_atomic(path, &bytes)),
        None => std::fs::remove_file(path),
    };
}
