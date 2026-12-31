//! What opens a workspace's or project's menu in the list: right click, a held finger, and the
//! buttons shown on hover, with the keyboard inside, or always on touch (`WorkspaceCard.tsx`,
//! `ProjectGroupSection.tsx`). The buttons lie over the row, so nothing moves when they show.

use rune::{Cursor, El, Icon, PointerKind, Tx, el, row};

use super::super::State;
use super::super::kit::{self, MenuAnchor, icons, radius};
use super::rows::{Ctx, ring_state, workspace_opener, worktree_row_el};
use super::space_menu::Target;
use crate::model::sidebar::tree::{SidebarGroup, WorkspaceNode, inline_workspace};

/// Whether the buttons of `id` show.
fn shown(s: &State, id: &str, touch: bool) -> bool {
    touch
        || s.sidebar.hovered_space.as_deref() == Some(id)
        || s.sidebar.focused_space.as_deref() == Some(id)
        || s.sidebar
            .space_dialog_opener
            .as_ref()
            .is_some_and(|(open, _)| open == id)
        || s.sidebar
            .space_menu
            .as_ref()
            .is_some_and(|m| m.target.id() == id)
}

fn button(cx: &Ctx<'_>, key: String, label: String, icon: &'static Icon, target: Target) -> El {
    let anchor = key.clone();
    let size = if cx.touch { 24.0 } else { 20.0 };
    kit::focusable(row(), cx.theme)
        .key(key)
        .size(size, size)
        .shrink_by(0.0)
        .center()
        .radius(radius::S)
        .role("button")
        .label(label.clone())
        .help(label)
        .cursor(Cursor::Pointer)
        .fill(cx.theme.raised)
        .on_press(move |st: &mut State, _: &mut Tx| {
            st.open_space_menu(
                target.clone(),
                MenuAnchor::Key(anchor.clone()),
                Some(anchor.clone()),
            );
        })
        .child(icons::view(icon, 13.0, cx.theme.muted))
}

/// Follows the pointer and the keyboard over `id`.
fn follow(wrap: El, id: &str) -> El {
    let (hover, focus) = (id.to_owned(), id.to_owned());
    wrap.on_hover_change(move |st: &mut State, hovered, _tx| {
        if hovered {
            st.sidebar.hovered_space = Some(hover.clone());
        } else if st.sidebar.hovered_space.as_deref() == Some(hover.as_str()) {
            st.sidebar.hovered_space = None;
        }
    })
    .on_focus_within_change(move |st: &mut State, focused, _tx| {
        if focused {
            st.sidebar.focused_space = Some(focus.clone());
            st.sidebar.space_dialog_opener = None;
        } else if st.sidebar.focused_space.as_deref() == Some(focus.as_str()) {
            st.sidebar.focused_space = None;
        }
    })
}

/// A workspace's row with its menu.
pub(super) fn worktree(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>) -> El {
    wrapped(s, node, cx, worktree_row_el(s, node, cx), 6.0)
}

/// A workspace's own line in a flat list, with its menu; the button lies on the room the line
/// keeps for it.
pub(super) fn flat(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>, selected: bool) -> El {
    let git = node.workspace.git.as_ref().map(|g| kit::GitSummary {
        branch: g.branch.as_deref().unwrap_or("detached"),
        ahead: g.ahead,
        behind: g.behind,
        insertions: g.insertions,
        deletions: g.deletions,
    });
    let note = node.workspace.note.trim();
    let line = kit::workspace_line(
        cx.theme,
        kit::WorkspaceLine {
            key: &format!("wt-{}", node.workspace.id),
            name: &node.label,
            git,
            state: ring_state(node.state),
            selected,
            pinned: node.workspace.pinned_at.is_some(),
            note: (!note.is_empty()).then_some(note),
        },
        workspace_opener(node),
    );
    let side = if cx.touch { 24.0 } else { 20.0 };
    wrapped(s, node, cx, line, (28.0 - side) / 2.0)
}

fn wrapped(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>, inner: El, top: f32) -> El {
    let id = node.workspace.id.clone();
    let row_key = format!("wt-{id}");
    let (pressed, held) = (Target::Workspace(id.clone()), Target::Workspace(id.clone()));
    let (pressed_key, held_key) = (row_key.clone(), row_key);
    // Built only while shown: a long list pays nothing for buttons nobody sees.
    let more = shown(s, &id, cx.touch).then(|| {
        button(
            cx,
            format!("space-menu-{id}"),
            format!("Actions for {}", node.label),
            &icons::MORE_HORIZONTAL,
            Target::Workspace(id.clone()),
        )
        .pin(None, Some(top), Some(5.0), None)
    });
    let wrap = el()
        .key(format!("wt-wrap-{id}"))
        .w_full()
        .min_w(0.0)
        .on_secondary_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .unwrap_or_else(|| pressed_key.clone());
            st.open_space_menu(pressed.clone(), MenuAnchor::Point([p.x, p.y]), Some(ret));
        })
        .long_press_pointer_kinds([PointerKind::Touch])
        .on_long_press(move |st: &mut State, p, tx| {
            let ret = tx
                .focused()
                .map(str::to_owned)
                .unwrap_or_else(|| held_key.clone());
            st.open_space_menu(held.clone(), MenuAnchor::Point([p.x, p.y]), Some(ret));
        })
        .child(inner)
        .children(more);
    follow(wrap, &id)
}

/// A project card's own buttons: the menu of its checkout and of the project.
pub(super) struct HeaderTools {
    project_id: String,
    /// `None` while they do not show.
    buttons: Option<El>,
}

pub(super) fn header_tools(s: &State, group: &SidebarGroup, cx: &Ctx<'_>) -> Option<HeaderTools> {
    let project = group.project.as_ref()?;
    // The checkout the header absorbs: with several workspaces each has its own line instead.
    let primary = inline_workspace(group);
    let visible = shown(s, &project.id, cx.touch)
        || primary.is_some_and(|n| shown(s, &n.workspace.id, false));
    let buttons = visible.then(|| {
        let mut buttons = row()
            .key(format!("{}-tools", project.id))
            .gap(2.0)
            .shrink_by(0.0);
        if let Some(node) = primary {
            let id = node.workspace.id.clone();
            buttons = buttons.child(button(
                cx,
                format!("space-menu-{id}"),
                format!("Actions for {}", node.label),
                &icons::GIT_BRANCH,
                Target::Workspace(id),
            ));
        }
        buttons.child(button(
            cx,
            format!("project-menu-{}", project.id),
            format!("{} actions", project.name),
            &icons::MORE_HORIZONTAL,
            Target::Project(project.id.clone()),
        ))
    });
    Some(HeaderTools {
        project_id: project.id.clone(),
        buttons,
    })
}

impl HeaderTools {
    /// Beside the "+" on touch, where nothing hovers; else over the end of the header.
    pub(super) fn around(self, header: El, add: El, touch: bool) -> El {
        if touch {
            let buttons = row().gap(2.0).children(self.buttons).child(add);
            // Keyed apart from the hover layout below: the pointer kind can change between frames.
            return kit::heading_with_add(header, buttons)
                .key(format!("{}-head-touch", self.project_id));
        }
        let wrap = el()
            .key(format!("{}-head-hover", self.project_id))
            .w_full()
            .min_w(0.0)
            .child(kit::heading_with_add(header, add))
            .children(
                self.buttons
                    .map(|b| b.pin(None, Some(6.0), Some(28.0), None)),
            );
        follow(wrap, &self.project_id)
    }
}
