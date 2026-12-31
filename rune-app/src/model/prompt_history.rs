//! Prompt history navigation with Up/Down arrows and bounded per-server disk persistence,
//! mirroring `frontend/src/components/session/promptHistory.ts`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::store::write_atomic;

pub const MAX_HISTORY: usize = 100;
/// Maximum number of chats kept in the per-server history file (LRU eviction).
pub const MAX_CHATS: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavState {
    pub index: Option<usize>,
    pub draft: String,
}

/// Per-server prompt history persisted to disk separately from `Saved`, bounded to [`MAX_CHATS`]
/// chats (most recently used at the end of `order`) and [`MAX_HISTORY`] prompts per chat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryStore {
    pub chats: BTreeMap<String, Vec<String>>,
    /// Chat keys ordered least-recently-used first, most-recently-used last.
    pub order: Vec<String>,
}

impl HistoryStore {
    pub fn get(&self, chat_key: &str) -> Option<&[String]> {
        self.chats.get(chat_key).map(Vec::as_slice)
    }

    pub fn push(&mut self, chat_key: &str, prompt: &str) {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return;
        }
        let list = self.chats.entry(chat_key.to_owned()).or_default();
        push_prompt_history(list, trimmed);
        self.order.retain(|k| k != chat_key);
        self.order.push(chat_key.to_owned());
        while self.order.len() > MAX_CHATS {
            let oldest = self.order.remove(0);
            self.chats.remove(&oldest);
        }
    }

    pub fn remove(&mut self, chat_key: &str) -> bool {
        self.order.retain(|k| k != chat_key);
        self.chats.remove(chat_key).is_some()
    }
}

/// Derives the per-server history file path next to `saved_path`.
pub fn history_path(saved_path: &Path) -> PathBuf {
    saved_path.with_extension("history.json")
}

/// Loads history from `path`; missing or malformed files yield an empty store.
pub fn load_file(path: &Path) -> HistoryStore {
    let mut store: HistoryStore = std::fs::read_to_string(path)
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or_default();
    for list in store.chats.values_mut() {
        if list.len() > MAX_HISTORY {
            let excess = list.len() - MAX_HISTORY;
            list.drain(..excess);
        }
    }
    store.order.retain(|k| store.chats.contains_key(k));
    for key in store.chats.keys() {
        if !store.order.contains(key) {
            store.order.push(key.clone());
        }
    }
    while store.order.len() > MAX_CHATS {
        let oldest = store.order.remove(0);
        store.chats.remove(&oldest);
    }
    store
}

static SAVING_HISTORY: Mutex<()> = Mutex::new(());

/// Writes through a temporary file, readable by this user only, serialized with [`save_unless`].
pub fn save(path: &Path, store: &HistoryStore) -> std::io::Result<()> {
    save_unless(path, store, &AtomicBool::new(false))
}

pub fn save_unless(path: &Path, store: &HistoryStore, stop: &AtomicBool) -> std::io::Result<()> {
    let _one = SAVING_HISTORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    write_atomic(path, &serde_json::to_vec(store)?)
}

/// Appends a submitted prompt (trimmed, non-empty, deduplicated against the most recent entry,
/// capped at `MAX_HISTORY`).
pub fn push_prompt_history(history: &mut Vec<String>, prompt: &str) {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return;
    }
    if history.last().map(String::as_str) == Some(trimmed) {
        return;
    }
    history.push(trimmed.to_owned());
    if history.len() > MAX_HISTORY {
        let excess = history.len() - MAX_HISTORY;
        history.drain(..excess);
    }
}

/// Whether ArrowUp should step into prompt history (empty buffer, caret at start, or already
/// navigating history).
pub fn can_step_history_up(text: &str, anchor: usize, focus: usize, nav: &HistoryNavState) -> bool {
    text.is_empty() || (anchor == 0 && focus == 0) || nav.index.is_some()
}

/// Whether ArrowDown should step forward in prompt history (currently navigating, and caret at
/// start or end).
pub fn can_step_history_down(
    text: &str,
    anchor: usize,
    focus: usize,
    nav: &HistoryNavState,
) -> bool {
    nav.index.is_some()
        && ((anchor == 0 && focus == 0) || (anchor == text.len() && focus == text.len()))
}

pub fn step_history_up(
    history: &[String],
    nav: &HistoryNavState,
    current_text: &str,
) -> Option<(String, HistoryNavState)> {
    if history.is_empty() {
        return None;
    }
    let draft = match nav.index {
        None => current_text.to_owned(),
        Some(_) => nav.draft.clone(),
    };
    let idx = match nav.index {
        None => history.len() - 1,
        Some(i) => i.saturating_sub(1),
    };
    Some((
        history[idx].clone(),
        HistoryNavState {
            index: Some(idx),
            draft,
        },
    ))
}

pub fn step_history_down(
    history: &[String],
    nav: &HistoryNavState,
) -> Option<(String, HistoryNavState)> {
    let idx = nav.index?;
    if idx + 1 < history.len() {
        let next = idx + 1;
        Some((
            history[next].clone(),
            HistoryNavState {
                index: Some(next),
                draft: nav.draft.clone(),
            },
        ))
    } else {
        Some((
            nav.draft.clone(),
            HistoryNavState {
                index: None,
                draft: String::new(),
            },
        ))
    }
}
