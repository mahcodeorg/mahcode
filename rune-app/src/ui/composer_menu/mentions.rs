//! `@` mention menu state, catalog/file loading with debounce, and keyboard handling.

use rune::{Key, KeyEvent, TextEdit, Tx, WakeKey};

use super::super::state::{Request, State};
use super::super::{ActivePage, Role};
use super::{LIST_KEY, commands};
use crate::model::mentions::{
    Mention, MentionItem, MentionKind, active_mention, active_path_mention, apply_mention,
    mention_matches,
};

pub const FILE_SEARCH_DEBOUNCE_SECS: f64 = 0.120;
pub const FILE_SEARCH_MENU_LIMIT: usize = 20;
pub const MENTION_FILES_WAKE: WakeKey = WakeKey::new(0x6d65_6e74_6669_6c65);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CatalogStatus {
    #[default]
    Idle,
    Loading,
    Ready(Vec<MentionItem>),
    Error(String),
}

#[derive(Default)]
pub struct MentionState {
    pub catalog: CatalogStatus,
    pub catalog_seq: u64,
    pub catalog_loaded_for_open: bool,
    pub file_items: Vec<MentionItem>,
    pub file_error: Option<String>,
    pub file_seq: u64,
    pub file_due_at: Option<f64>,
    pub file_query_key: Option<(String, String)>,
    pub dismissed_at: Option<usize>,
    pub selection_key: String,
    pub selection_index: usize,
}

impl MentionState {
    pub fn reset(&mut self) {
        self.catalog = CatalogStatus::Idle;
        self.catalog_seq = self.catalog_seq.wrapping_add(1);
        self.catalog_loaded_for_open = false;
        self.file_items.clear();
        self.file_error = None;
        self.file_seq = self.file_seq.wrapping_add(1);
        self.file_due_at = None;
        self.file_query_key = None;
        self.dismissed_at = None;
        self.selection_key.clear();
        self.selection_index = 0;
    }
}

pub fn active_tokens(s: &State) -> Option<(Option<Mention>, Option<Mention>, Mention)> {
    if s.active_page != ActivePage::Chat
        || s.new_session_target().is_some()
        || s.overlay_open()
        || s.has_open_dialog()
        || commands::is_open(s)
    {
        return None;
    }
    let sid = s.chat_id()?;
    if s.session_private(&sid) || s.input_blocked(&sid) || s.session_role(&sid) == Some(Role::Child)
    {
        return None;
    }
    let caret = s.draft.focus;
    let name = active_mention(&s.draft.text, caret);
    let path = s
        .overview
        .store
        .session(&sid)
        .and_then(|sess| sess.workspace_id.as_ref())
        .and_then(|_| active_path_mention(&s.draft.text, caret));
    let mention = path.clone().or_else(|| name.clone())?;
    Some((name, path, mention))
}

pub fn is_open(s: &State) -> bool {
    let Some((_, _, mention)) = active_tokens(s) else {
        return false;
    };
    s.composer_menu.mentions.dismissed_at != Some(mention.start)
}

pub fn mention_row_key(item: &MentionItem) -> String {
    let kind = match item.kind {
        MentionKind::Skill => "skill",
        MentionKind::Agent => "agent",
        MentionKind::File => "file",
        MentionKind::Dir => "dir",
    };
    format!("mention-{kind}-{}", item.name)
}

pub fn matches_and_selected(s: &State) -> (Vec<MentionItem>, usize) {
    let Some((name, path, mention)) = active_tokens(s) else {
        return (Vec::new(), 0);
    };
    let mut out = Vec::new();
    if let Some(nm) = &name
        && let CatalogStatus::Ready(items) = &s.composer_menu.mentions.catalog
    {
        out.extend(mention_matches(items, &nm.query));
    }
    if path.is_some() {
        out.extend(s.composer_menu.mentions.file_items.iter().cloned());
    }
    let key = format!("{}:{}", mention.start, mention.query);
    let selected = if s.composer_menu.mentions.selection_key == key && !out.is_empty() {
        s.composer_menu
            .mentions
            .selection_index
            .min(out.len().saturating_sub(1))
    } else {
        0
    };
    (out, selected)
}

/// Syncs mention catalog loading and debounced file search after a draft or caret change.
pub fn sync(s: &mut State, tx: Option<&mut Tx>) {
    let Some((name, path, mention)) = active_tokens(s) else {
        s.composer_menu.mentions.dismissed_at = None;
        s.composer_menu.mentions.catalog_loaded_for_open = false;
        clear_file_search(&mut s.composer_menu.mentions);
        return;
    };
    if s.composer_menu.mentions.dismissed_at == Some(mention.start) {
        s.composer_menu.mentions.catalog_loaded_for_open = false;
        clear_file_search(&mut s.composer_menu.mentions);
        return;
    }

    let Some(session_id) = s.chat_id() else {
        return;
    };

    if name.is_some() {
        if !s.composer_menu.mentions.catalog_loaded_for_open {
            s.composer_menu.mentions.catalog_loaded_for_open = true;
            if !matches!(s.composer_menu.mentions.catalog, CatalogStatus::Ready(_)) {
                s.composer_menu.mentions.catalog = CatalogStatus::Loading;
            }
            s.composer_menu.mentions.catalog_seq =
                s.composer_menu.mentions.catalog_seq.wrapping_add(1);
            let token = s.composer_menu.mentions.catalog_seq;
            s.ask(Request::MentionCatalog {
                session_id: session_id.clone(),
                token,
            });
        }
    } else {
        s.composer_menu.mentions.catalog_loaded_for_open = false;
    }

    let workspace_id = s
        .overview
        .store
        .session(&session_id)
        .and_then(|sess| sess.workspace_id.clone());
    if let (Some(pm), Some(ws_id)) = (path, workspace_id) {
        let next_key = (ws_id, pm.query);
        if s.composer_menu.mentions.file_query_key.as_ref() != Some(&next_key) {
            s.composer_menu.mentions.file_query_key = Some(next_key);
            s.composer_menu.mentions.file_seq = s.composer_menu.mentions.file_seq.wrapping_add(1);
            let due = s.clock_now + FILE_SEARCH_DEBOUNCE_SECS;
            s.composer_menu.mentions.file_due_at = Some(due);
            if let Some(tx) = tx {
                tx.wake_at_key(MENTION_FILES_WAKE, due);
            }
        }
    } else {
        clear_file_search(&mut s.composer_menu.mentions);
    }
}

fn clear_file_search(m: &mut MentionState) {
    m.file_seq = m.file_seq.wrapping_add(1);
    m.file_due_at = None;
    m.file_query_key = None;
    m.file_items.clear();
    m.file_error = None;
}

pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let Some(due) = s.composer_menu.mentions.file_due_at else {
        return false;
    };
    if clock < due {
        tx.wake_at_key(MENTION_FILES_WAKE, due);
        return false;
    }
    s.composer_menu.mentions.file_due_at = None;
    let Some((workspace_id, query)) = s.composer_menu.mentions.file_query_key.clone() else {
        return false;
    };
    let Some(session_id) = s.chat_id() else {
        return false;
    };
    let token = s.composer_menu.mentions.file_seq;
    s.ask(Request::MentionFiles {
        session_id,
        workspace_id,
        query,
        limit: FILE_SEARCH_MENU_LIMIT,
        token,
    });
    false
}

pub fn on_mention_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    sync(s, Some(tx));
    if !is_open(s) {
        return false;
    }
    let Some((_, _, mention)) = active_tokens(s) else {
        return false;
    };
    let (matches, selected) = matches_and_selected(s);
    let key = format!("{}:{}", mention.start, mention.query);

    match ev.key {
        Key::Escape => {
            s.composer_menu.mentions.dismissed_at = Some(mention.start);
            clear_file_search(&mut s.composer_menu.mentions);
            true
        }
        Key::Up => {
            let next = selected.saturating_sub(1);
            s.composer_menu.mentions.selection_key = key;
            s.composer_menu.mentions.selection_index = next;
            if let Some(item) = matches.get(next) {
                tx.scroll_into_view_in(LIST_KEY, mention_row_key(item));
            }
            true
        }
        Key::Down => {
            let max = matches.len().saturating_sub(1);
            let next = (selected + 1).min(max);
            s.composer_menu.mentions.selection_key = key;
            s.composer_menu.mentions.selection_index = next;
            if let Some(item) = matches.get(next) {
                tx.scroll_into_view_in(LIST_KEY, mention_row_key(item));
            }
            true
        }
        Key::Tab | Key::Enter => {
            if ev.key == Key::Enter && ev.mods.shift {
                return false;
            }
            if let Some(item) = matches.get(selected) {
                pick_item(s, &mention, item, tx);
                return true;
            }
            if ev.key == Key::Enter {
                s.composer_menu.mentions.dismissed_at = Some(mention.start);
                clear_file_search(&mut s.composer_menu.mentions);
                return false;
            }
            true
        }
        _ => false,
    }
}

pub fn pick_item(s: &mut State, mention: &Mention, item: &MentionItem, tx: &mut Tx) {
    let (next_text, cursor) = apply_mention(&s.draft.text, mention, item.kind, &item.name);
    let mut edit = TextEdit::new(next_text);
    edit.set_caret(cursor);
    edit.focused = true;
    s.draft = edit;
    s.composer_menu.on_draft_changed(&s.draft.text);
    sync(s, Some(tx));
    s.save();
    tx.focus("draft", tx.by_keys());
}
