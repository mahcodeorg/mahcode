//! Shared floating menu above the message box for `/` slash commands and `@` mentions,
//! plus prompt history navigation with Up/Down arrows.

pub mod commands;
pub mod view;

pub use view::view;

use rune::{Key, KeyEvent, Tx};

use crate::model::commands::SlashSelection;

/// Key of the scrollable list inside the composer menu (for `scroll_into_view_in`).
pub const LIST_KEY: &str = "composer-menu-list";
/// Key of the floating popup container.
pub const MENU_KEY: &str = "composer-menu";

#[derive(Default)]
pub struct ComposerMenuState {
    pub slash_selection: SlashSelection,
    pub slash_dismissed: bool,
    pub slash_last_query: Option<String>,
}

impl ComposerMenuState {
    /// Closes any open menu and drops pending list state when switching chat, tab, draft, or server.
    pub fn close_for_chat_switch(&mut self) {
        self.slash_selection = SlashSelection::default();
        self.slash_dismissed = false;
        self.slash_last_query = None;
    }

    pub fn on_draft_changed(&mut self, text: &str) {
        let query = crate::model::commands::suggestion_query(text).map(str::to_owned);
        if query != self.slash_last_query {
            self.slash_dismissed = false;
            self.slash_last_query = query;
        }
    }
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
    let _ = Key::Escape;
    false
}
