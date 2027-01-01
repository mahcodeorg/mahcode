//! Which full-page view covers the chat in the main area.

use super::State;

/// Top-level main-area page in the app; only one covers the chat at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivePage {
    #[default]
    Chat,
    Automations,
    Memories,
    /// The draft of a session that does not exist yet.
    NewSession,
}

impl State {
    /// Closes whichever page covers the chat; true when one did.
    pub(in crate::ui) fn close_pages(&mut self) -> bool {
        self.close_combine_dialog();
        std::mem::replace(&mut self.active_page, ActivePage::Chat) != ActivePage::Chat
    }
}
