//! Shared floating menu above the message box for `/` slash commands and `@` mentions,
//! plus prompt history navigation with Up/Down arrows.

pub mod commands;
pub mod history;
pub mod mentions;
pub mod view;

pub use mentions::poll;
pub use view::view;

use std::collections::HashMap;

use rune::{KeyEvent, Tx};

use crate::model::commands::SlashSelection;
use crate::model::prompt_history::HistoryNavState;

/// Key of the scrollable list inside the composer menu (for `scroll_into_view_in`).
pub const LIST_KEY: &str = "composer-menu-list";
/// Key of the floating popup container.
pub const MENU_KEY: &str = "composer-menu";

#[derive(Default)]
pub struct ComposerMenuState {
    pub slash_selection: SlashSelection,
    pub slash_dismissed: bool,
    pub slash_last_query: Option<String>,
    pub mentions: mentions::MentionState,
    pub prompt_history: HashMap<String, Vec<String>>,
    pub history_nav: HistoryNavState,
}

impl ComposerMenuState {
    /// Closes any open menu and drops pending list state when switching chat, tab, draft, or server.
    pub fn close_for_chat_switch(&mut self) {
        self.slash_selection = SlashSelection::default();
        self.slash_dismissed = false;
        self.slash_last_query = None;
        self.mentions.reset();
        self.history_nav = HistoryNavState::default();
    }

    /// Drops all per-server state including in-memory prompt history.
    pub fn reset_for_server(&mut self) {
        self.close_for_chat_switch();
        self.prompt_history.clear();
    }

    pub fn on_draft_changed(&mut self, text: &str) {
        let query = crate::model::commands::suggestion_query(text).map(str::to_owned);
        if query != self.slash_last_query {
            self.slash_dismissed = false;
            self.slash_last_query = query;
        }
    }
}

/// Syncs menu state (e.g. mention catalog/file search) after a draft edit.
pub fn sync_after_edit(s: &mut super::State, tx: &mut Tx) {
    history::reset_nav(s);
    s.composer_menu.on_draft_changed(&s.draft.text);
    mentions::sync(s, Some(tx));
}

/// Handles `ArrowUp`, `ArrowDown`, `Tab`, `Enter`, and `Escape` on the chat composer.
/// Returns `true` when the key was consumed and must not reach `TextEdit` or `on_submit`.
pub fn on_composer_key(s: &mut super::State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.draft.is_composing() {
        return false;
    }
    if commands::on_slash_key(s, ev, tx) {
        return true;
    }
    if mentions::on_mention_key(s, ev, tx) {
        return true;
    }
    if history::on_history_key(s, ev) {
        return true;
    }
    false
}
