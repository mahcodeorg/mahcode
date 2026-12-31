//! The workspaces of a card with no project (grouped by status, or not at all): one flat list,
//! each workspace a line with its sessions under it, as `WorkspaceCard.tsx` draws it with
//! `variant="section"`. No "Sessions" or "Worktrees" headings; the web has none here.

use rune::{El, col};

use super::super::State;
use super::super::kit::space;
use super::projects::session_list;
use super::rows::Ctx;
use super::space_rows;
use crate::model::sidebar::tree::{SidebarGroup, WorkspaceNode};

/// Between two workspaces (`space-y-1.5`).
const BETWEEN: f32 = 6.0;
/// Where the sessions start in from the line (`ml-[7px]`).
const SESSIONS_IN: f32 = 7.0;
/// Where a worktree nested under its parent starts in (`pl-3`).
const CHILDREN_IN: f32 = 12.0;

/// The workspace the open chat or the open draft belongs to.
fn active_workspace<'a>(s: &'a State, cx: &'a Ctx<'_>) -> Option<&'a str> {
    if let Some(target) = s.new_session_target() {
        return target.workspace_id.as_deref();
    }
    let open = s.managed_session_id()?;
    cx.maps.sessions_by_id.get(open)?.workspace_id.as_deref()
}

pub(super) fn fill(s: &State, group: &SidebarGroup, cx: &Ctx<'_>, body: El) -> El {
    let active = active_workspace(s, cx);
    let cards = col()
        .key(format!("flat-list-{}", group.key))
        .w_full()
        .min_w(0.0)
        .gap(BETWEEN)
        .children(
            group
                .workspaces
                .iter()
                .map(|node| card(s, node, cx, active)),
        );
    // The web has no gap between a project's "Sessions" heading and the first line.
    let lift = if group.project.is_some() {
        -space::HAIR
    } else {
        0.0
    };
    body.child(cards.mt(lift))
}

/// The one checkout a project header absorbs: no line of its own, its sessions straight away
/// and its worktrees under them (`variant="inline"`).
pub(super) fn fill_inline(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>, body: El) -> El {
    let mut body = body.children(session_list(s, node, cx));
    if !node.children.is_empty() {
        body = body.child(children(s, node, cx, 0.0));
    }
    body
}

fn children(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>, indent: f32) -> El {
    col()
        .key(format!("flat-worktrees-{}", node.workspace.id))
        .w_full()
        .min_w(0.0)
        .pl(indent)
        .pt(space::XS)
        .gap(space::HAIR)
        .children(node.children.iter().map(|c| space_rows::worktree(s, c, cx)))
}

fn card(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>, active: Option<&str>) -> El {
    let selected = active == Some(node.workspace.id.as_str());
    let line = space_rows::flat(s, node, cx, selected);
    let sessions = session_list(s, node, cx);
    if sessions.is_empty() && node.children.is_empty() {
        return line;
    }
    let mut out = col()
        .key(format!("flat-{}", node.workspace.id))
        .w_full()
        .min_w(0.0)
        .child(line);
    if !sessions.is_empty() {
        out = out.child(
            col()
                .key(format!("flat-sessions-{}", node.workspace.id))
                .w_full()
                .min_w(0.0)
                .pl(SESSIONS_IN)
                .pt(1.0)
                .gap(space::HAIR)
                .children(sessions),
        );
    }
    if !node.children.is_empty() {
        out = out.child(children(s, node, cx, CHILDREN_IN));
    }
    out
}
