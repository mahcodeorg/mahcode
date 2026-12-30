//! Assembles the personal bots section and the project cards, following
//! `ProjectGroupSection.tsx`, `WorkspaceCard.tsx` and `BotSection.tsx`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{El, col, el};

use super::super::State;
use super::super::kit::{self, radius, space};
use super::flat_list;
use super::rows::{Ctx, bot_face_el, bot_row_el, ring_state, session_row_el};
use super::space_rows;
use crate::model::overview::types::Session;
use crate::model::sidebar::status::{SessionUiState, session_ui_state};
use crate::model::sidebar::tree::{
    DEFAULT_VISIBLE_SESSIONS, SidebarGroup, WorkspaceNode, bots_collapsed_key, build_sidebar_tree,
    expanded_key, inline_workspace, partition_bots, pinned_first, split_visible,
};
use crate::model::sidebar::types::WorkspaceKind;
use crate::model::types::Bot;

pub fn ordered_session_ids(s: &State, groups: &[SidebarGroup]) -> Rc<[String]> {
    let mut out = Vec::new();
    for group in groups {
        if s.sidebar.collapsed.contains(&group.key) {
            continue;
        }
        for node in &group.workspaces {
            for session in pinned_first(&node.sessions) {
                if !s.is_session_hidden(&session.id) {
                    out.push(session.id.clone());
                }
            }
        }
    }
    Rc::from(out)
}

pub fn build_view_groups(s: &State, maps: &SidebarMaps<'_>) -> Vec<SidebarGroup> {
    let store = &s.sidebar.store;
    let all_workspaces: Vec<_> = store
        .workspaces
        .values()
        .flat_map(|list| list.iter().cloned())
        .collect();
    let prefs = &store.ui_state.prefs.sidebar;
    let mut groups = build_sidebar_tree(
        &store.projects,
        &all_workspaces,
        s.overview.store.sessions().data.unwrap_or_default(),
        prefs,
        &maps.bot_session_ids,
    );
    if prefs.group_by == "status" || prefs.group_by == "none" {
        return groups;
    }
    // A project's bots show while its workspaces are still being read.
    let present: HashSet<String> = groups
        .iter()
        .flat_map(|g| std::iter::once(g).chain(&g.children))
        .filter_map(|g| g.project.as_ref().map(|p| p.id.clone()))
        .collect();
    for project in &store.projects {
        if project.hidden_at.is_some()
            || present.contains(&project.id)
            || !store.workspaces_for(&project.id).is_empty()
        {
            continue;
        }
        if maps.by_project.contains_key(&project.id) {
            groups.push(SidebarGroup {
                key: format!("project:{}", project.id),
                label: project.name.clone(),
                project: Some(project.clone()),
                status: None,
                workspaces: Vec::new(),
                children: Vec::new(),
            });
        }
    }
    groups
}

/// The rows of one section, with the slot a dragged one would land in behind them.
pub fn bot_list(s: &State, section: &str, bots: &[&Bot], cx: &Ctx<'_>) -> El {
    let slot = s
        .sidebar
        .drag
        .as_ref()
        .filter(|d| d.section_key == section)
        .and_then(|d| d.slot());
    let draggable = (bots.len() > 1).then_some(section);
    col()
        .key(format!("bot-list-{section}"))
        .w_full()
        .min_w(0.0)
        .gap(space::HAIR)
        .children(slot.map(|(top, height)| {
            el().key("bot-drop-slot")
                .pin(Some(2.0), Some(top), Some(2.0), None)
                .h(height)
                .radius(radius::L)
                .fill(cx.theme.accent.alpha(0.10))
                .border(1.5, cx.theme.accent.alpha(0.55))
        }))
        .children(bots.iter().map(|bot| bot_row_el(s, bot, cx, draggable)))
}

/// A project's bots under a heading with "+": a row each, or a strip of faces once folded.
fn bots_block(
    s: &State,
    mut body: El,
    project_id: &str,
    label: &str,
    bots: &[&Bot],
    cx: &Ctx<'_>,
) -> El {
    let key = bots_collapsed_key(project_id);
    let open = !s.sidebar.collapsed.contains(&key);
    let toggle = key.clone();
    // Without bots there is nothing to fold.
    let heading = if bots.is_empty() {
        kit::section_heading(cx.theme, "Bots")
    } else {
        kit::fold_heading(
            cx.theme,
            &format!("{key}-head"),
            "Bots",
            open,
            move |st: &mut State| st.toggle_sidebar_fold(&toggle),
        )
    };
    let project = project_id.to_owned();
    let add = kit::add_button(
        cx.theme,
        &format!("add-bot:{project_id}"),
        &format!("Add a bot to {label}"),
        move |st: &mut State| st.open_new_bot_dialog(&project),
    );
    body = body.child(kit::heading_with_add(heading, add));
    if bots.is_empty() {
        return body;
    }
    if open {
        return body.child(bot_list(s, &key, bots, cx));
    }
    let faces = bots.iter().map(|bot| bot_face_el(s, bot, cx));
    body.child(kit::face_strip(&key, faces))
}

/// One workspace's sessions: the first few, what needs a look, and "Show more".
pub(super) fn session_list(s: &State, node: &WorkspaceNode, cx: &Ctx<'_>) -> Vec<El> {
    let ordered: Vec<Session> = pinned_first(&node.sessions)
        .into_iter()
        .filter(|sess| !s.is_session_hidden(&sess.id))
        .cloned()
        .collect();
    let key = expanded_key(&node.workspace.id);
    let expanded = s.sidebar.collapsed.contains(&key);
    let (visible, hidden, can_collapse) =
        split_visible(&ordered, expanded, DEFAULT_VISIBLE_SESSIONS, |x| {
            s.managed_session_id() == Some(x.id.as_str())
                || !matches!(
                    session_ui_state(x, false),
                    SessionUiState::Idle | SessionUiState::Done
                )
        });
    let mut rows: Vec<El> = visible
        .into_iter()
        .map(|session| session_row_el(s, session, cx))
        .collect();
    if hidden > 0 || can_collapse {
        let label = if can_collapse {
            "Show less".to_owned()
        } else {
            format!("Show {hidden} more")
        };
        let toggle = key.clone();
        rows.push(kit::more_row(
            cx.theme,
            &format!("more-{}", node.workspace.id),
            &label,
            move |st: &mut State| st.toggle_sidebar_fold(&toggle),
        ));
    }
    rows
}

pub fn project_card_el(s: &State, group: &SidebarGroup, cx: &Ctx<'_>) -> El {
    let theme = cx.theme;
    let open = !s.sidebar.collapsed.contains(&group.key);
    let inline = inline_workspace(group);
    let git = inline
        .and_then(|node| node.workspace.git.as_ref())
        .map(|g| kit::GitSummary {
            branch: g.branch.as_deref().unwrap_or("detached"),
            ahead: g.ahead,
            behind: g.behind,
            insertions: g.insertions,
            deletions: g.deletions,
        });
    let count = group
        .workspaces
        .iter()
        .flat_map(|node| &node.sessions)
        .filter(|session| !s.is_session_hidden(&session.id))
        .count();
    // A folded card still says that something inside wants a look.
    let mark = inline
        .filter(|node| !open && !matches!(node.state, SessionUiState::Idle | SessionUiState::Done))
        .map(|node| ring_state(node.state));

    let mut body = col().w_full().min_w(0.0).gap(space::HAIR);

    if group.project.is_none() {
        // Grouped by status or not at all: one flat list of workspaces, as the web.
        body = flat_list::fill(s, group, cx, body);
    } else {
        if let Some(project) = &group.project {
            let bots = cx.maps.by_project.get(&project.id);
            let bots = bots.map_or(&[][..], Vec::as_slice);
            body = bots_block(s, body, &project.id, &group.label, bots, cx);
        }

        // The project's own checkout lists its sessions; every other workspace gets a row.
        let (primary, others): (Vec<&WorkspaceNode>, Vec<&WorkspaceNode>) = group
            .workspaces
            .iter()
            .partition(|n| n.workspace.kind == WorkspaceKind::Primary);
        let others_empty =
            others.is_empty() && group.workspaces.iter().all(|n| n.children.is_empty());
        if let Some(project) = &group.project {
            let id = project.id.clone();
            let add = kit::add_button(
                theme,
                &format!("add-session:{id}"),
                &format!("New session in {}", group.label),
                move |st: &mut State| st.open_draft_in_project(&id),
            );
            let heading = kit::section_heading(theme, "Sessions");
            body = body.child(kit::heading_with_add(heading, add));
        }
        if primary.iter().any(|n| !n.sessions.is_empty()) {
            for node in &primary {
                body = body.children(session_list(s, node, cx));
            }
        }
        let nested = group.workspaces.iter().flat_map(|n| n.children.iter());
        if !others.is_empty() || nested.clone().next().is_some() {
            body = body.child(kit::section_heading(theme, "Worktrees"));
            for node in others {
                body = body.child(space_rows::worktree(s, node, cx));
                let sessions = session_list(s, node, cx);
                if !sessions.is_empty() {
                    body = body.child(kit::indented(sessions));
                }
                for child in &node.children {
                    body = body.child(kit::indented([space_rows::worktree(s, child, cx)]));
                }
            }
            for node in &primary {
                for child in &node.children {
                    body = body.child(space_rows::worktree(s, child, cx));
                }
            }
        }

        for sub in &group.children {
            body = body.child(project_card_el(s, sub, cx));
        }

        if group.children.is_empty()
            && count == 0
            && others_empty
            && !group
                .project
                .as_ref()
                .is_some_and(|p| cx.maps.by_project.contains_key(&p.id))
        {
            body = body.child(kit::empty_line(theme, "No bots or sessions yet"));
        }
    }

    let add = group.project.as_ref().map(|project| {
        let id = project.id.clone();
        kit::add_button(
            theme,
            &format!("add-workspace:{id}"),
            &format!("New workspace in {}", group.label),
            move |st: &mut State| st.open_new_workspace(Some(&id)),
        )
    });
    let touch = cx.touch;
    let frame = space_rows::header_tools(s, group, cx).map(|tools| {
        Box::new(move |header, add| tools.around(header, add, touch)) as kit::HeaderFrame<'_>
    });
    let key = group.key.clone();
    kit::project_card(
        theme,
        kit::ProjectCard {
            key: &group.key,
            title: &group.label,
            count,
            git,
            mark,
            open,
            add,
            frame,
        },
        move |st: &mut State| st.toggle_sidebar_fold(&key),
        body,
    )
}

pub struct SidebarMaps<'a> {
    /// Both in the order of `State::bots`: creation, then the person's arrangement.
    pub personal: Vec<&'a Bot>,
    pub by_project: HashMap<String, Vec<&'a Bot>>,
    pub sessions_by_id: HashMap<&'a str, &'a Session>,
    pub managed_by_owner: HashMap<&'a str, Vec<&'a Session>>,
    pub running_by_owner: HashMap<&'a str, usize>,
    pub bot_session_ids: HashSet<&'a str>,
}

pub fn build_maps(s: &State) -> SidebarMaps<'_> {
    let (personal, by_project) = partition_bots(&s.bots);
    let sessions = s.overview.store.sessions().data.unwrap_or_default();
    let mut sessions_by_id = HashMap::with_capacity(sessions.len());
    let mut managed_by_owner: HashMap<&str, Vec<&Session>> = HashMap::new();
    let mut running_by_owner: HashMap<&str, usize> = HashMap::new();
    for session in sessions {
        sessions_by_id.insert(session.id.as_str(), session);
        if session.archived_at.is_none()
            && let Some(owner) = session.owner_session_id.as_deref()
        {
            managed_by_owner.entry(owner).or_default().push(session);
            if session.status == "running" {
                *running_by_owner.entry(owner).or_default() += 1;
            }
        }
    }
    for list in managed_by_owner.values_mut() {
        list.sort_by_cached_key(|sess| {
            let stamp = if sess.updated_at.is_empty() {
                sess.created_at.as_str()
            } else {
                sess.updated_at.as_str()
            };
            std::cmp::Reverse((
                sess.running(),
                crate::model::sidebar::time::parse_timestamp_ms(Some(stamp)),
            ))
        });
    }
    let bot_session_ids: HashSet<&str> = s.bots.iter().map(|b| b.session_id.as_str()).collect();
    SidebarMaps {
        personal,
        by_project,
        sessions_by_id,
        managed_by_owner,
        running_by_owner,
        bot_session_ids,
    }
}
