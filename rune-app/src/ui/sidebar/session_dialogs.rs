//! Session menu dialogs: Rename, Move to workspace, Delete, and Bulk delete.
//! Follows `frontend/src/components/sidebar/{SidebarDialogs,SessionDialogs,MoveToWorkspaceMenu}.tsx`.

use rune::{Cursor, El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

use super::super::State;
use super::super::kit::{self, Dialog, Look, Theme, icons, radius, size, space};
use crate::model::sidebar::types::WorkspaceKind;

pub const RENAME_DIALOG_KEY: &str = "rename-session-dialog";
pub const MOVE_DIALOG_KEY: &str = "move-session-dialog";
pub const DELETE_DIALOG_KEY: &str = "delete-session-dialog";
pub const BULK_DELETE_DIALOG_KEY: &str = "bulk-delete-sessions-dialog";

#[derive(Clone, Debug)]
pub enum SessionDialog {
    Rename {
        session_id: String,
        title: Box<TextEdit>,
    },
    Move {
        session_id: String,
    },
    Delete {
        session_id: String,
    },
    BulkDelete {
        session_ids: Vec<String>,
    },
}

impl State {
    pub fn open_rename_session_dialog(&mut self, session_id: &str) {
        let Some(session) = self.overview.store.session(session_id) else {
            return;
        };
        let initial = session.title.clone().unwrap_or_default();
        self.sidebar.session_dialog = Some(SessionDialog::Rename {
            session_id: session_id.to_owned(),
            title: Box::new(TextEdit::new(initial)),
        });
    }

    pub fn open_move_session_dialog(&mut self, session_id: &str) {
        if self.overview.store.session(session_id).is_none() {
            return;
        }
        self.sidebar.session_dialog = Some(SessionDialog::Move {
            session_id: session_id.to_owned(),
        });
    }

    pub fn open_delete_session_dialog(&mut self, session_id: &str) {
        if self.overview.store.session(session_id).is_none() {
            return;
        }
        self.sidebar.session_dialog = Some(SessionDialog::Delete {
            session_id: session_id.to_owned(),
        });
    }

    pub fn open_bulk_delete_sessions_dialog(&mut self) {
        let sessions = self.overview.store.sessions().data.unwrap_or_default();
        let ids: Vec<String> = sessions
            .iter()
            .filter(|s| self.sidebar.session_selection.selected.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.sidebar.session_dialog = Some(SessionDialog::BulkDelete { session_ids: ids });
    }

    pub fn close_session_dialog(&mut self, tx: &mut Tx, restore_focus: bool) {
        let opener = self.sidebar.session_dialog_opener.take();
        if matches!(
            self.sidebar.session_dialog.take(),
            Some(SessionDialog::BulkDelete { .. })
        ) {
            self.sidebar.session_selection =
                crate::model::sidebar::selection::SelectionState::default();
        }
        if restore_focus && let Some(sid) = opener {
            self.sidebar.focused_session = Some(sid.clone());
            tx.return_focus(format!("sess-menu-{sid}"), tx.by_keys());
        }
    }

    pub(super) fn forget_gone_session_dialog(&mut self, exists: &dyn Fn(&str) -> bool) {
        let drop_dialog = match &mut self.sidebar.session_dialog {
            Some(SessionDialog::Rename { session_id, .. })
            | Some(SessionDialog::Move { session_id })
            | Some(SessionDialog::Delete { session_id }) => !exists(session_id),
            Some(SessionDialog::BulkDelete { session_ids }) => {
                session_ids.retain(|id| exists(id));
                session_ids.is_empty()
            }
            None => false,
        };
        if drop_dialog {
            self.sidebar.session_dialog = None;
        }
    }
}

pub fn dialog(s: &State, theme: &Theme, narrow: bool) -> Option<El> {
    let dlg = s.sidebar.session_dialog.as_ref()?;
    match dlg {
        SessionDialog::Rename { session_id, title } => {
            s.overview.store.session(session_id)?;
            Some(rename_dialog(theme, session_id, title, narrow))
        }
        SessionDialog::Move { session_id } => {
            let session = s.overview.store.session(session_id)?;
            Some(move_dialog(s, theme, session, narrow))
        }
        SessionDialog::Delete { session_id } => {
            let session = s.overview.store.session(session_id)?;
            Some(delete_dialog(theme, session, narrow))
        }
        SessionDialog::BulkDelete { session_ids } => {
            if session_ids.is_empty() {
                return None;
            }
            Some(bulk_delete_dialog(theme, session_ids, narrow))
        }
    }
}

fn rename_dialog(theme: &Theme, session_id: &str, title: &TextEdit, narrow: bool) -> El {
    let can_submit = !title.text.trim().is_empty();
    let sid_input = session_id.to_owned();
    let sid_submit = session_id.to_owned();
    let sid_btn = session_id.to_owned();

    let input = text_input(title, theme.text(size::UI, 400.0))
        .key("rename-session-input")
        .placeholder("\u{2009}Session title", theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .label("Title")
        .single_line()
        .autofocus()
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|st: &mut State| {
            if let Some(SessionDialog::Rename { title, .. }) = &mut st.sidebar.session_dialog {
                title
            } else {
                &mut st.sidebar.rename_fallback
            }
        })
        .on_submit(move |st: &mut State, tx: &mut Tx| {
            let next = match &st.sidebar.session_dialog {
                Some(SessionDialog::Rename { session_id, title }) if session_id == &sid_input => {
                    title.text.clone()
                }
                _ => return,
            };
            if next.trim().is_empty() {
                return;
            }
            st.rename_session(&sid_submit, &next);
            st.close_session_dialog(tx, true);
        });

    let field_box = row()
        .w_full()
        .min_w(0.0)
        .h(38.0)
        .px(space::M)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(
            1.0,
            if title.focused {
                theme.accent
            } else {
                theme.border
            },
        )
        .child(input);

    let body = col()
        .w_full()
        .px(space::L)
        .pt(if narrow { space::L } else { 0.0 })
        .pb(space::M)
        .gap(space::XS)
        .child(
            text("Title")
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.fg),
        )
        .child(field_box);

    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .child(el().grow(1.0).min_w(0.0))
        .child(kit::small_button(
            theme,
            "rename-session-cancel",
            None,
            "Cancel",
            Look::Quiet,
            |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
        ))
        .child(
            kit::small_button(
                theme,
                "rename-session-save",
                None,
                "Save",
                Look::Accent,
                move |st: &mut State, tx: &mut Tx| {
                    let next = match &st.sidebar.session_dialog {
                        Some(SessionDialog::Rename { title, .. }) => title.text.clone(),
                        _ => return,
                    };
                    if next.trim().is_empty() {
                        return;
                    }
                    st.rename_session(&sid_btn, &next);
                    st.close_session_dialog(tx, true);
                },
            )
            .disabled(!can_submit),
        );

    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: RENAME_DIALOG_KEY,
            title: "Rename session",
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
    )
}

fn move_dialog(
    s: &State,
    theme: &Theme,
    session: &crate::model::overview::types::Session,
    narrow: bool,
) -> El {
    let workspaces = s.sidebar.store.workspaces_for(&session.project_id);
    let current_ws = session.workspace_id.as_deref();
    let sid = session.id.clone();

    let body = if workspaces.is_empty() {
        col().w_full().px(space::L).py(space::XL).center().child(
            text("No workspaces available")
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.muted),
        )
    } else {
        let mut list = col().w_full().min_w(0.0).gap(space::XS);
        for ws in workspaces {
            let is_current = current_ws == Some(ws.id.as_str());
            let ws_label = ws.display_name.as_deref().unwrap_or(&ws.name);
            let branch = ws.git.as_ref().and_then(|g| g.branch.as_deref());

            let mut top = row().w_full().min_w(0.0).gap(6.0).center_y().child(
                text(ws_label.to_owned())
                    .font(theme.text(size::UI, 550.0))
                    .color(if is_current { theme.fg } else { theme.muted })
                    .truncate()
                    .min_w(0.0),
            );
            if ws.kind == WorkspaceKind::Primary {
                top = top.child(
                    row()
                        .px(6.0)
                        .py(2.0)
                        .radius(radius::S)
                        .fill(theme.fg.alpha(0.08))
                        .shrink_by(0.0)
                        .child(
                            text("primary")
                                .font(theme.text(size::MICRO, 550.0))
                                .color(theme.muted),
                        ),
                );
            }

            let mut left = col().grow(1.0).min_w(0.0).gap(2.0).child(top);
            if let Some(branch) = branch
                && !branch.is_empty()
            {
                left = left.child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(4.0)
                        .center_y()
                        .child(icons::view(&icons::GIT_BRANCH, 11.0, theme.muted))
                        .child(
                            text(branch.to_owned())
                                .font(theme.mono(size::TINY))
                                .color(theme.muted)
                                .truncate()
                                .min_w(0.0),
                        ),
                );
            }

            let mut item = kit::focusable(row(), theme)
                .key(format!("move-ws-{}", ws.id))
                .w_full()
                .min_w(0.0)
                .px(space::M)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .radius(radius::L)
                .role("button")
                .label(ws_label.to_owned())
                .child(left);
            if is_current {
                item = item
                    .fill(theme.fg.alpha(0.08))
                    .border(1.0, theme.border)
                    .child(icons::view(&icons::TICK, 14.0, theme.muted))
                    .disabled(true);
            } else {
                let target_ws = ws.id.clone();
                let target_sid = sid.clone();
                item = item
                    .cursor(Cursor::Pointer)
                    .hover_fill(theme.hover)
                    .on_press(move |st: &mut State, tx: &mut Tx| {
                        st.move_session_to_workspace(&target_sid, &target_ws);
                        st.close_session_dialog(tx, true);
                    });
            }
            list = list.child(item);
        }
        col()
            .w_full()
            .max_h(288.0)
            .px(space::M)
            .pt(if narrow { space::L } else { 0.0 })
            .pb(space::M)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
    };

    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: MOVE_DIALOG_KEY,
            title: "Move session",
            subtitle: Some(session.label()),
            width: 440.0,
            body,
            footer: None,
        },
        narrow,
        |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
    )
}

fn delete_dialog(
    theme: &Theme,
    session: &crate::model::overview::types::Session,
    narrow: bool,
) -> El {
    let sid = session.id.clone();
    let body = col()
        .w_full()
        .px(space::L)
        .pt(if narrow { space::L } else { 0.0 })
        .pb(space::M)
        .child(
            text(format!(
                "Delete ‘{}’? This permanently removes the session and its subagent history.",
                session.label()
            ))
            .font(theme.text(size::SMALL, 450.0))
            .color(theme.fg)
            .wrap()
            .w_full(),
        );

    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .child(el().grow(1.0).min_w(0.0))
        .child(kit::small_button(
            theme,
            "delete-session-cancel",
            None,
            "Cancel",
            Look::Quiet,
            |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
        ))
        .child(kit::small_button(
            theme,
            "delete-session-confirm",
            Some(&icons::TRASH),
            "Delete",
            Look::Danger,
            move |st: &mut State, tx: &mut Tx| {
                st.close_session_dialog(tx, false);
                st.delete_session_now(&sid);
            },
        ));

    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: DELETE_DIALOG_KEY,
            title: "Delete session",
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
    )
}

fn bulk_delete_dialog(theme: &Theme, session_ids: &[String], narrow: bool) -> El {
    let count = session_ids.len();
    let noun = if count == 1 { "session" } else { "sessions" };
    let title = format!("Delete {count} {noun}");
    let ids = session_ids.to_vec();

    let body = col()
        .w_full()
        .px(space::L)
        .pt(if narrow { space::L } else { 0.0 })
        .pb(space::M)
        .child(
            text(format!(
                "Permanently delete {count} selected {noun} and their subagent history?"
            ))
            .font(theme.text(size::SMALL, 450.0))
            .color(theme.fg)
            .wrap()
            .w_full(),
        );

    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .child(el().grow(1.0).min_w(0.0))
        .child(kit::small_button(
            theme,
            "bulk-delete-cancel",
            None,
            "Cancel",
            Look::Quiet,
            |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
        ))
        .child(kit::small_button(
            theme,
            "bulk-delete-confirm",
            Some(&icons::TRASH),
            &format!("Delete {count}"),
            Look::Danger,
            move |st: &mut State, tx: &mut Tx| {
                st.close_session_dialog(tx, false);
                st.bulk_delete_sessions(&ids);
            },
        ));

    kit::sheet_dialog_tx(
        theme,
        Dialog {
            key: BULK_DELETE_DIALOG_KEY,
            title: &title,
            subtitle: None,
            width: 420.0,
            body,
            footer: Some(footer),
        },
        narrow,
        |st: &mut State, tx: &mut Tx| st.close_session_dialog(tx, true),
    )
}
