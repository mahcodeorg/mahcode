//! Workspace and project menu logic with no UI: the requests (`workspacesHttp.ts`), the removal
//! wording and counts (`projectActions.ts`), the dirty check (`sidebarActions.ts`) and the manual
//! order (`workspaceOrder.ts`, `workspaceSiblings.ts`).

use std::collections::HashSet;

use serde_json::{Value, json};

use super::order::{OrderMove, apply_move};
use super::tree::{SidebarGroup, WorkspaceNode, compare_arranged, compare_pinned};
use super::types::{Workspace, WorkspaceKind};
use crate::model::overview::types::Session;
use crate::model::settings::api::{call_json, encode, parse_refusal, read_only, request_json};
use crate::model::settings::types::Refusal;
use crate::model::source::Source;

/// `PATCH /api/workspaces/{id}`.
pub fn patch_workspace(source: &Source, id: &str, patch: &Value) -> Result<Workspace, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    let path = format!("/api/workspaces/{}", encode(id));
    call_json(client, "PATCH", &path, Some(patch), 30, "workspace")
}

fn delete(source: &Source, path: &str) -> Result<String, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    // Removing a worktree or a project's sessions can take a while.
    let (status, text) = request_json(client, "DELETE", path, None, 120)?;
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        Err(parse_refusal(status, &text))
    }
}

/// `DELETE /api/workspaces/{id}`, with `?force=true` only after the second question.
pub fn delete_workspace(source: &Source, id: &str, force: bool) -> Result<(), Refusal> {
    let query = if force { "?force=true" } else { "" };
    delete(source, &format!("/api/workspaces/{}{query}", encode(id))).map(|_| ())
}

/// `DELETE /api/projects/{id}`; the answer names the sessions that went with it.
pub fn delete_project(source: &Source, id: &str) -> Result<Vec<String>, Refusal> {
    let text = delete(source, &format!("/api/projects/{}", encode(id)))?;
    let body: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
    Ok(body["deleted_sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

/// Whether a refused delete is about uncommitted files, so a forced one may be offered.
pub fn is_dirty(refusal: &Refusal) -> bool {
    let code = refusal.code.as_deref();
    if code == Some("workspace_dirty") {
        return true;
    }
    if refusal.status == 409 && code.is_some() {
        return false;
    }
    let text = refusal.message.to_lowercase();
    text.contains("modified or untracked") || text.contains("--force") || refusal.status == 409
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectStats {
    /// Top-level sessions; subagent children are counted with their parent.
    pub sessions: usize,
    /// Sessions of any depth running now.
    pub running: usize,
}

pub fn project_stats<'a>(
    sessions: impl Iterator<Item = &'a Session> + Clone,
    project_id: &str,
) -> ProjectStats {
    let ids: HashSet<&str> = sessions.clone().map(|s| s.id.as_str()).collect();
    let mut stats = ProjectStats::default();
    for session in sessions.filter(|s| s.project_id == project_id) {
        let attached = session.hidden == Some(true)
            || session.hidden != Some(false)
                && session
                    .owner_session_id
                    .as_deref()
                    .is_some_and(|owner| ids.contains(owner));
        if session.parent_session_id.is_none() && !attached {
            stats.sessions += 1;
        }
        if session.status == "running" {
            stats.running += 1;
        }
    }
    stats
}

/// What removal does, in the web's words.
pub fn remove_message(name: &str, path: &str, sessions: usize) -> String {
    let files = if path.is_empty() {
        String::new()
    } else {
        format!(" Files in {path} are not touched.")
    };
    if sessions == 0 {
        return format!("Remove '{name}' from mahcode? It has no sessions.{files}");
    }
    let plural = if sessions == 1 { "" } else { "s" };
    format!(
        "Remove '{name}' from mahcode? This permanently deletes its {sessions} session{plural}, including subagent history.{files}"
    )
}

/// The lists a workspace can be moved within, as shown: a project's worktrees and each one's
/// children, pinned apart from the rest since pinned stay on top. A primary checkout has no row
/// of its own, so it is not in one.
pub fn siblings(groups: &[SidebarGroup]) -> Vec<Vec<String>> {
    fn split<'a>(nodes: impl Iterator<Item = &'a WorkspaceNode> + Clone) -> [Vec<String>; 2] {
        [true, false].map(|pinned| {
            nodes
                .clone()
                .filter(|n| n.workspace.pinned_at.is_some() == pinned)
                .map(|n| n.workspace.id.clone())
                .collect()
        })
    }
    let mut out = Vec::new();
    for group in groups {
        out.extend(split(
            group
                .workspaces
                .iter()
                .filter(|n| n.workspace.kind != WorkspaceKind::Primary),
        ));
        for node in &group.workspaces {
            out.extend(split(node.children.iter()));
        }
        out.extend(siblings(&group.children));
    }
    out.retain(|list| !list.is_empty());
    out
}

/// The `sort_order` writes for one move. `all` is every workspace of the project, hidden ones
/// too, so they keep their places.
pub fn plan_move<'a>(all: &'a [Workspace], mv: &OrderMove) -> Vec<(&'a Workspace, i64)> {
    let mut current: Vec<&Workspace> = all.iter().collect();
    current.sort_by(|a, b| compare_pinned(a, b).then_with(|| compare_arranged(a, b)));
    let ids: Vec<String> = current.iter().map(|w| w.id.clone()).collect();
    apply_move(&ids, mv)
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let workspace = *current.iter().find(|w| &w.id == id)?;
            let index = i64::try_from(index).ok()?;
            (workspace.sort_order != Some(index)).then_some((workspace, index))
        })
        .collect()
}
