//! Session action menu (right-click, `...` button, touch long press).
//! Follows `frontend/src/components/sidebar/SidebarMenus.tsx` (`SessionContextMenu`).

use rune::{El, Tx};

use super::super::State;
use super::super::kit::{self, MenuAnchor, MenuEntry, MenuSpec, Theme, ToastTone, icons};
use crate::model::session_actions::resume_command;
use crate::model::sidebar::selection::SelectionState;

pub const MENU_KEY: &str = "session-action-menu";
pub const MENU_WIDTH: f32 = 212.0;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenSessionMenu {
    pub session_id: String,
    pub anchor: MenuAnchor,
    pub return_focus: Option<String>,
}

impl State {
    pub fn open_session_menu(
        &mut self,
        session_id: String,
        anchor: MenuAnchor,
        return_focus: Option<String>,
    ) {
        if !self
            .sidebar
            .session_selection
            .selected
            .contains(&session_id)
            && !self.sidebar.session_selection.selected.is_empty()
            && !self.combine.touch_selection
        {
            self.sidebar.session_selection = SelectionState::default();
        }
        self.sidebar.session_menu = Some(OpenSessionMenu {
            session_id,
            anchor,
            return_focus,
        });
    }

    pub fn close_session_menu(&mut self, tx: &mut Tx, restore_focus: bool) {
        let Some(open) = self.sidebar.session_menu.take() else {
            return;
        };
        if restore_focus && let Some(key) = open.return_focus {
            if key.starts_with("sess-menu-") {
                self.sidebar.focused_session = Some(open.session_id);
            }
            tx.return_focus(key, tx.by_keys());
        }
    }

    /// Closes the menu as its pick opens a dialog, remembering the opener so focus can return.
    pub(super) fn leave_session_menu_for_dialog(&mut self, tx: &mut Tx) {
        self.sidebar.session_dialog_opener = self
            .sidebar
            .session_menu
            .as_ref()
            .filter(|m| {
                m.return_focus
                    .as_deref()
                    .is_some_and(|k| k.starts_with("sess-menu-"))
            })
            .map(|m| m.session_id.clone());
        self.close_session_menu(tx, false);
    }

    /// Keeps open session menus, dialogs, and selection valid when sessions change or vanish.
    pub(in crate::ui) fn forget_gone_session_overlays(&mut self) {
        let existing: std::collections::HashSet<String> = self
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .iter()
            .filter(|s| !self.is_session_hidden(&s.id))
            .map(|s| s.id.clone())
            .collect();
        let exists = |id: &str| existing.contains(id);

        if let Some(menu) = &self.sidebar.session_menu
            && !exists(&menu.session_id)
        {
            self.sidebar.session_menu = None;
        }
        self.sidebar
            .session_selection
            .selected
            .retain(|id| exists(id));
        if self
            .sidebar
            .session_selection
            .anchor
            .as_deref()
            .is_some_and(|id| !exists(id))
        {
            self.sidebar.session_selection.anchor = None;
        }
        self.prune_combine_sources(&exists);
        self.forget_gone_session_dialog(&exists);
    }

    /// Closes/prunes any open session menu, dialog or selection for a remotely deleted session.
    pub(in crate::ui) fn forget_session_overlay_for(&mut self, session_id: &str) {
        if self
            .sidebar
            .session_menu
            .as_ref()
            .is_some_and(|m| m.session_id == session_id)
        {
            self.sidebar.session_menu = None;
        }
        self.sidebar.session_selection.selected.remove(session_id);
        if self.sidebar.session_selection.anchor.as_deref() == Some(session_id) {
            self.sidebar.session_selection.anchor = None;
        }
        self.prune_combine_sources(&|id| id != session_id);
        self.forget_gone_session_dialog(&|id| id != session_id);
    }
}

/// Renders the open session context menu overlay, if any.
pub fn overlay(s: &State, theme: &Theme) -> Option<El> {
    let open = s.sidebar.session_menu.as_ref()?;
    let session = s.overview.store.session(&open.session_id)?;
    let label = format!("Actions for {}", session.label());
    let pinned = session.pinned_at.is_some();
    let archived = session.archived_at.is_some();
    let unread = session.unread;
    let can_move = s.sidebar.store.workspaces_for(&session.project_id).len() > 1;

    let selected_count = if s.sidebar.session_selection.selected.contains(&session.id) {
        s.sidebar.session_selection.selected.len()
    } else {
        1
    };
    let bulk = selected_count > 1;

    let mut entries: Vec<MenuEntry<State>> = Vec::new();

    let sid = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-rename",
        "Rename",
        Some(&icons::PENCIL),
        move |st: &mut State, tx: &mut Tx| {
            st.leave_session_menu_for_dialog(tx);
            st.open_rename_session_dialog(&sid);
        },
    ));

    let sid = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-fork",
        "Fork session",
        Some(&icons::GIT_FORK),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            st.fork_session(&sid);
        },
    ));

    let sid = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-pin",
        if pinned { "Unpin" } else { "Pin" },
        Some(if pinned { &icons::PIN_OFF } else { &icons::PIN }),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            st.toggle_pin_session(&sid);
        },
    ));

    let sid = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-read",
        if unread {
            "Mark as read"
        } else {
            "Mark as unread"
        },
        Some(if unread {
            &icons::CIRCLE
        } else {
            &icons::CIRCLE_DOT
        }),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            st.toggle_read_session(&sid);
        },
    ));

    if can_move {
        let sid = session.id.clone();
        entries.push(MenuEntry::item(
            "sess-menu-item-move",
            "Move to workspace…",
            Some(&icons::FOLDER_INPUT),
            move |st: &mut State, tx: &mut Tx| {
                st.leave_session_menu_for_dialog(tx);
                st.open_move_session_dialog(&sid);
            },
        ));
    }

    entries.push(MenuEntry::Separator);

    let title_to_copy = session.label();
    entries.push(MenuEntry::item(
        "sess-menu-item-copy-name",
        "Copy session name",
        Some(&icons::COPY),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            tx.copy(title_to_copy.clone());
            st.show_toast("Session name copied", ToastTone::Info);
        },
    ));

    let id_to_copy = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-copy-id",
        "Copy session ID",
        Some(&icons::COPY),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            tx.copy(id_to_copy.clone());
            st.show_toast("Session ID copied", ToastTone::Info);
        },
    ));

    let cmd_to_copy = resume_command(&session.id, s.resume_address().as_deref());
    entries.push(MenuEntry::item(
        "sess-menu-item-copy-resume",
        "Copy resume command",
        Some(&icons::TERMINAL),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            tx.copy(cmd_to_copy.clone());
            st.show_toast("Resume command copied", ToastTone::Info);
        },
    ));

    entries.push(MenuEntry::Separator);

    if s.drawer.window_width() < crate::ui::NARROW && s.sidebar.tab == super::Tab::Projects {
        let sid = session.id.clone();
        let selecting =
            s.combine.touch_selection && !s.sidebar.session_selection.selected.is_empty();
        let selected = s.sidebar.session_selection.selected.contains(&sid);
        let label = if !selecting {
            "Select sessions"
        } else if selected {
            "Deselect session"
        } else {
            "Select session"
        };
        entries.push(MenuEntry::item(
            "sess-menu-item-select",
            label,
            None,
            move |st: &mut State, tx: &mut Tx| {
                st.close_session_menu(tx, true);
                st.click_session_row(
                    &sid,
                    &[],
                    crate::model::sidebar::selection::ClickModifiers {
                        ctrl: true,
                        ..Default::default()
                    },
                );
                st.combine.touch_selection = !st.sidebar.session_selection.selected.is_empty();
            },
        ));
    }
    if bulk {
        entries.push(
            MenuEntry::item(
                "sess-menu-item-combine",
                "Combine sessions…",
                Some(&icons::MERGE),
                |st: &mut State, tx: &mut Tx| {
                    st.leave_session_menu_for_dialog(tx);
                    st.open_combine_dialog();
                },
            )
            .disabled(s.combine_eligibility().is_err()),
        );
    }

    let sid = session.id.clone();
    entries.push(MenuEntry::item(
        "sess-menu-item-archive",
        if archived { "Unarchive" } else { "Archive" },
        Some(if archived {
            &icons::ARCHIVE_RESTORE
        } else {
            &icons::ARCHIVE
        }),
        move |st: &mut State, tx: &mut Tx| {
            st.close_session_menu(tx, true);
            st.toggle_archive_session(&sid);
        },
    ));

    let sid = session.id.clone();
    let delete_label = if bulk {
        format!("Delete {selected_count} sessions")
    } else {
        "Delete".to_owned()
    };
    entries.push(
        MenuEntry::item(
            "sess-menu-item-delete",
            delete_label,
            Some(&icons::TRASH),
            move |st: &mut State, tx: &mut Tx| {
                st.leave_session_menu_for_dialog(tx);
                if bulk {
                    st.open_bulk_delete_sessions_dialog();
                } else {
                    st.open_delete_session_dialog(&sid);
                }
            },
        )
        .danger(true),
    );

    Some(kit::menu(
        theme,
        MenuSpec {
            key: MENU_KEY,
            label: &label,
            anchor: open.anchor.clone(),
            width: MENU_WIDTH,
        },
        entries,
        |st: &mut State, tx: &mut Tx| st.close_session_menu(tx, true),
    ))
}
