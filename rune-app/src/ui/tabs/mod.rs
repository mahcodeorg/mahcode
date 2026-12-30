//! Desktop tab strip (`frontend/src/components/tabs/TabStrip.tsx`, wide >= 900 px only).

pub mod menu;
pub mod pinned;
pub mod strip;

pub use pinned::tab_tooltip;

use crate::model::layout::ops::has_tab_shell;
use crate::ui::{ActivePage, State};

/// Payload attached to sidebar session rows and bots when dragged toward the tab strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDragPayload {
    pub session_id: String,
}

/// Payload attached to an unpinned tab inside the strip for reordering or pinning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabDragPayload {
    pub tab_id: String,
    pub kind: crate::model::layout::TabKind,
    pub ref_id: String,
}

/// Payload attached to a pinned tab for reordering within the pinned section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedTabDragPayload {
    pub pin_id: String,
}

/// True when the desktop tab strip replaces the header bar (>= 900 px, chat page, tabs/pins open).
pub fn shows_strip(s: &State, narrow: bool) -> bool {
    !narrow
        && matches!(s.active_page, ActivePage::Chat | ActivePage::NewSession)
        && has_tab_shell(s.layout.as_ref(), s.pinned_tabs().len())
}
