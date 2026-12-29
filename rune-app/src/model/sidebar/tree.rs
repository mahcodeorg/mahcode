//! Pure sidebar tree grouping, ordering, filtering and bot/session helpers.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::status::{SessionUiState, rollup_sessions_state};
use super::types::{Project, SidebarPrefs, Workspace, WorkspaceKind};
use crate::model::overview::types::Session;
use crate::model::types::Bot;

pub const DEFAULT_VISIBLE_SESSIONS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceNode {
    pub workspace: Workspace,
    pub project: Option<Project>,
    pub sessions: Vec<Session>,
    pub state: SessionUiState,
    pub label: String,
    pub children: Vec<WorkspaceNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SidebarGroup {
    pub key: String,
    pub label: String,
    pub project: Option<Project>,
    pub status: Option<SessionUiState>,
    pub workspaces: Vec<WorkspaceNode>,
    pub children: Vec<SidebarGroup>,
}

pub fn bots_collapsed_key(project_id: &str) -> String {
    format!("bots:{project_id}")
}

pub fn expanded_key(workspace_id: &str) -> String {
    format!("more:{workspace_id}")
}

/// Letters before case, close to the web's `localeCompare`.
pub fn by_name(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// Newest first; id settles ties.
pub fn newest_first(a_created: &str, a_id: &str, b_created: &str, b_id: &str) -> Ordering {
    b_created.cmp(a_created).then_with(|| a_id.cmp(b_id))
}

/// Pinned workspaces always come before unpinned ones.
pub fn compare_pinned(a: &Workspace, b: &Workspace) -> Ordering {
    a.pinned_at.is_none().cmp(&b.pinned_at.is_none())
}

/// Never-arranged workspaces first (newest on top), then manual `sort_order`.
pub fn compare_arranged(a: &Workspace, b: &Workspace) -> Ordering {
    let ao = a.sort_order.unwrap_or(-1);
    let bo = b.sort_order.unwrap_or(-1);
    ao.cmp(&bo)
        .then_with(|| newest_first(&a.created_at, &a.id, &b.created_at, &b.id))
}

fn compare_nodes(a: &WorkspaceNode, b: &WorkspaceNode, sort: &str) -> Ordering {
    compare_pinned(&a.workspace, &b.workspace).then_with(|| match sort {
        "recent" => b
            .workspace
            .last_activity_at
            .cmp(&a.workspace.last_activity_at)
            .then_with(|| {
                newest_first(
                    &a.workspace.created_at,
                    &a.workspace.id,
                    &b.workspace.created_at,
                    &b.workspace.id,
                )
            }),
        "name" => by_name(&a.label, &b.label).then_with(|| {
            newest_first(
                &a.workspace.created_at,
                &a.workspace.id,
                &b.workspace.created_at,
                &b.workspace.id,
            )
        }),
        _ => compare_arranged(&a.workspace, &b.workspace),
    })
}

/// Sort items by their position in `order`; unlisted items keep their given order at the end.
pub fn sort_by_order<T>(items: &[T], order: &[String], id_of: impl Fn(&T) -> &str) -> Vec<T>
where
    T: Clone,
{
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();
    let mut out = items.to_vec();
    out.sort_by_key(|item| rank.get(id_of(item)).copied().unwrap_or(order.len()));
    out
}

/// Partition bots into `(personal, by_project)`.
pub fn partition_bots(bots: &[Bot]) -> (Vec<&Bot>, HashMap<String, Vec<&Bot>>) {
    let mut personal = Vec::new();
    let mut by_project: HashMap<String, Vec<&Bot>> = HashMap::new();
    for bot in bots {
        if bot.personal() {
            personal.push(bot);
        } else {
            by_project
                .entry(bot.details.project_id.clone())
                .or_default()
                .push(bot);
        }
    }
    (personal, by_project)
}

/// A project with exactly one primary workspace shows its branch inline on the project header.
pub fn inline_workspace(group: &SidebarGroup) -> Option<&WorkspaceNode> {
    if group.project.is_none() || group.workspaces.len() != 1 {
        return None;
    }
    let only = &group.workspaces[0];
    (only.workspace.kind == WorkspaceKind::Primary).then_some(only)
}

/// Return visible sessions (first `limit` plus any matching `keep`), and hidden count.
pub fn split_visible(
    ordered: &[Session],
    expanded: bool,
    limit: usize,
    keep: impl Fn(&Session) -> bool,
) -> (Vec<&Session>, usize, bool) {
    let collapsed: Vec<&Session> = ordered
        .iter()
        .enumerate()
        .filter(|(i, s)| *i < limit || keep(s))
        .map(|(_, s)| s)
        .collect();
    let visible: Vec<&Session> = if expanded {
        ordered.iter().collect()
    } else {
        collapsed.clone()
    };
    let hidden = ordered.len().saturating_sub(visible.len());
    let can_collapse = expanded && collapsed.len() < ordered.len();
    (visible, hidden, can_collapse)
}

/// Pinned sessions first; the rest keep their order.
pub fn pinned_first(sessions: &[Session]) -> Vec<&Session> {
    let mut pinned = Vec::new();
    let mut rest = Vec::new();
    for s in sessions {
        if s.pinned_at.is_some() {
            pinned.push(s);
        } else {
            rest.push(s);
        }
    }
    pinned.extend(rest);
    pinned
}

fn matches_filter(node: &WorkspaceNode, filter: &str) -> bool {
    match filter {
        "active" => matches!(
            node.state,
            SessionUiState::NeedsYou | SessionUiState::Working | SessionUiState::Failed
        ),
        "unread" => {
            node.state == SessionUiState::DoneUnread
                || node.sessions.iter().any(|s| s.unread)
                || node.children.iter().any(|c| {
                    c.state == SessionUiState::DoneUnread || c.sessions.iter().any(|s| s.unread)
                })
        }
        _ => true,
    }
}

/// Build ordered sidebar project groups from projects, workspaces, sessions and prefs.
pub fn build_sidebar_tree(
    projects: &[Project],
    workspaces: &[Workspace],
    sessions: &[Session],
    prefs: &SidebarPrefs,
    bot_session_ids: &HashSet<&str>,
) -> Vec<SidebarGroup> {
    let project_by_id: HashMap<&str, &Project> = projects
        .iter()
        .filter(|p| p.hidden_at.is_none())
        .map(|p| (p.id.as_str(), p))
        .collect();

    let mut sessions_by_ws: HashMap<&str, Vec<Session>> = HashMap::new();
    for s in sessions {
        // Subagents, and sessions a bot runs unless it shows them, are not listed.
        let hidden =
            s.hidden == Some(true) || (s.owner_session_id.is_some() && s.hidden != Some(false));
        if hidden || s.parent_session_id.is_some() || bot_session_ids.contains(s.id.as_str()) {
            continue;
        }
        if !prefs.show_archived && s.archived_at.is_some() {
            continue;
        }
        if let Some(ws_id) = s.workspace_id.as_deref() {
            sessions_by_ws.entry(ws_id).or_default().push(s.clone());
        }
    }

    let mut visible_nodes: Vec<WorkspaceNode> = Vec::new();
    let mut node_index_by_id: HashMap<String, usize> = HashMap::new();
    for ws in workspaces {
        let Some(&project) = project_by_id.get(ws.project_id.as_str()) else {
            continue;
        };
        if !prefs.show_archived && ws.archived_at.is_some() {
            continue;
        }
        if !prefs.show_external_worktrees && ws.kind == WorkspaceKind::External {
            continue;
        }
        let mut ws_sessions = sessions_by_ws.remove(ws.id.as_str()).unwrap_or_default();
        ws_sessions.sort_by(|a, b| {
            if prefs.sort == "recent" {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| newest_first(&a.created_at, &a.id, &b.created_at, &b.id))
            } else {
                newest_first(&a.created_at, &a.id, &b.created_at, &b.id)
            }
        });
        if !prefs.show_empty_primary && ws.kind == WorkspaceKind::Primary && ws_sessions.is_empty()
        {
            continue;
        }
        let state = rollup_sessions_state(&ws_sessions);
        let label = ws.title().to_owned();
        let idx = visible_nodes.len();
        node_index_by_id.insert(ws.id.clone(), idx);
        visible_nodes.push(WorkspaceNode {
            workspace: ws.clone(),
            project: Some(project.clone()),
            sessions: ws_sessions,
            state,
            label,
            children: Vec::new(),
        });
    }

    // Nest managed/child workspaces under their top-level same-project ancestor.
    let mut parent_map: Vec<Option<usize>> = vec![None; visible_nodes.len()];
    for (idx, node) in visible_nodes.iter().enumerate() {
        let mut visited = HashSet::new();
        visited.insert(node.workspace.id.as_str());
        let mut cur = node;
        let mut top_parent: Option<usize> = None;
        while let Some(pid) = cur.workspace.parent_workspace_id.as_deref() {
            if !visited.insert(pid) {
                top_parent = None;
                break;
            }
            let Some(&p_idx) = node_index_by_id.get(pid) else {
                break;
            };
            let parent = &visible_nodes[p_idx];
            if parent.workspace.archived_at.is_some()
                || parent.workspace.project_id != cur.workspace.project_id
            {
                break;
            }
            top_parent = Some(p_idx);
            cur = parent;
        }
        parent_map[idx] = top_parent;
    }

    // Attach children to parents cleanly.
    let mut children_by_parent: HashMap<usize, Vec<WorkspaceNode>> = HashMap::new();
    let mut top_level: Vec<(usize, WorkspaceNode)> = Vec::new();
    for (idx, node) in visible_nodes.into_iter().enumerate() {
        if let Some(p_idx) = parent_map[idx] {
            children_by_parent.entry(p_idx).or_default().push(node);
        } else {
            top_level.push((idx, node));
        }
    }

    let mut nodes: Vec<WorkspaceNode> = Vec::new();
    for (idx, mut node) in top_level {
        if let Some(mut kids) = children_by_parent.remove(&idx) {
            kids.sort_by(|a, b| compare_nodes(a, b, &prefs.sort));
            let mut all_sessions = node.sessions.clone();
            for kid in &kids {
                all_sessions.extend(kid.sessions.iter().cloned());
            }
            node.state = rollup_sessions_state(&all_sessions);
            node.children = kids;
        }
        if matches_filter(&node, &prefs.filter) {
            nodes.push(node);
        }
    }

    if prefs.group_by == "none" {
        nodes.sort_by(|a, b| compare_nodes(a, b, &prefs.sort));
        return if nodes.is_empty() {
            Vec::new()
        } else {
            vec![SidebarGroup {
                key: "all".to_owned(),
                label: "Workspaces".to_owned(),
                project: None,
                status: None,
                workspaces: nodes,
                children: Vec::new(),
            }]
        };
    }

    if prefs.group_by == "status" {
        let mut by_status: HashMap<SessionUiState, Vec<WorkspaceNode>> = HashMap::new();
        for node in nodes {
            by_status.entry(node.state).or_default().push(node);
        }
        let mut out = Vec::new();
        for state in super::status::SESSION_UI_STATE_PRIORITY {
            if let Some(mut list) = by_status.remove(&state) {
                list.sort_by(|a, b| compare_nodes(a, b, &prefs.sort));
                let key = format!("status:{}", state.label().to_ascii_lowercase());
                out.push(SidebarGroup {
                    key,
                    label: state.label().to_owned(),
                    project: None,
                    status: Some(state),
                    workspaces: list,
                    children: Vec::new(),
                });
            }
        }
        return out;
    }

    // Default: group by project.
    let mut by_project: HashMap<String, Vec<WorkspaceNode>> = HashMap::new();
    for node in nodes {
        by_project
            .entry(node.workspace.project_id.clone())
            .or_default()
            .push(node);
    }

    let compare_projects = |a: &Project, b: &Project| {
        let ao = a.sort_order.unwrap_or(i64::MAX);
        let bo = b.sort_order.unwrap_or(i64::MAX);
        ao.cmp(&bo).then_with(|| by_name(&a.name, &b.name))
    };

    let mut children_by_project_parent: HashMap<&str, Vec<&Project>> = HashMap::new();
    let mut top_projects: Vec<&Project> = Vec::new();
    for &project in project_by_id.values() {
        let valid_parent = project
            .parent_project_id
            .as_deref()
            .filter(|pid| *pid != project.id)
            .and_then(|pid| project_by_id.get(pid).copied())
            .filter(|parent| parent.parent_project_id.is_none());
        if let Some(parent) = valid_parent {
            children_by_project_parent
                .entry(parent.id.as_str())
                .or_default()
                .push(project);
        } else {
            top_projects.push(project);
        }
    }
    top_projects.sort_by(|a, b| compare_projects(a, b));

    let make_group = |project: &Project, by_project: &mut HashMap<String, Vec<WorkspaceNode>>| {
        let mut ws_list = by_project.remove(&project.id).unwrap_or_default();
        ws_list.sort_by(|a, b| compare_nodes(a, b, &prefs.sort));
        SidebarGroup {
            key: format!("project:{}", project.id),
            label: project.name.clone(),
            project: Some(project.clone()),
            status: None,
            workspaces: ws_list,
            children: Vec::new(),
        }
    };

    let mut groups = Vec::new();
    for project in top_projects {
        let mut kids = Vec::new();
        if let Some(mut sub_projects) = children_by_project_parent.remove(project.id.as_str()) {
            sub_projects.sort_by(|a, b| compare_projects(a, b));
            for sub in sub_projects {
                if by_project.contains_key(&sub.id) {
                    kids.push(make_group(sub, &mut by_project));
                }
            }
        }
        // Keep projects that have workspaces or sub-projects.
        // Note: empty projects with bots are kept by the UI if bots_by_project has them.
        if !by_project.contains_key(&project.id) && kids.is_empty() {
            continue;
        }
        let mut group = make_group(project, &mut by_project);
        group.children = kids;
        groups.push(group);
    }
    groups
}
