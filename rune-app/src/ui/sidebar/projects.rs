//! Assembles the personal bots section and the project cards.

use std::collections::{HashMap, HashSet};

use rune::{El, col};

use super::super::State;
use super::super::kit::{self, Theme, space};
use super::rows::{bot_row_el, session_row_el, worktree_row_el};
use crate::model::overview::types::Session;
use crate::model::sidebar::tree::{
    DEFAULT_VISIBLE_SESSIONS, SidebarGroup, build_sidebar_tree, expanded_key, inline_workspace,
    partition_bots, pinned_first, sort_by_order,
};
use crate::model::types::Bot;

pub fn build_view_groups<'a>(
    s: &'a State,
    by_project: &HashMap<String, Vec<&'a Bot>>,
    bot_session_ids: &HashSet<&str>,
) -> Vec<SidebarGroup> {
    let store = &s.sidebar.store;
    let all_workspaces: Vec<_> = store
        .workspaces
        .values()
        .flat_map(|list| list.iter().cloned())
        .collect();
    let mut groups = build_sidebar_tree(
        &store.projects,
        &all_workspaces,
        &store.sessions,
        &store.ui_state.prefs.sidebar,
        bot_session_ids,
    );
    // Include projects that have bots even if they have no visible workspaces yet.
    let present: HashSet<String> = groups
        .iter()
        .filter_map(|g| g.project.as_ref().map(|p| p.id.clone()))
        .collect();
    for project in &store.projects {
        if project.hidden_at.is_some() || present.contains(&project.id) {
            continue;
        }
        if by_project
            .get(&project.id)
            .is_some_and(|list| !list.is_empty())
        {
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

pub fn personal_section(
    s: &State,
    personal_bots: &[&Bot],
    sessions_by_id: &HashMap<&str, &Session>,
    running_by_owner: &HashMap<&str, usize>,
    now_ms: i64,
    theme: &Theme,
) -> Option<El> {
    if personal_bots.is_empty() {
        return None;
    }
    let key = "section:personal";
    let open = !s.sidebar.collapsed.contains(key);
    let ordered = sort_by_order(personal_bots, &s.sidebar.store.ui_state.bot_order, |b| {
        b.id.as_str()
    });
    let mut body = col().w_full().min_w(0.0).gap(space::HAIR);
    for bot in ordered {
        let session = sessions_by_id.get(bot.session_id.as_str()).copied();
        let running = running_by_owner
            .get(bot.session_id.as_str())
            .copied()
            .unwrap_or(0);
        body = body.child(bot_row_el(s, bot, session, running, now_ms, theme));
    }
    let key_owned = key.to_owned();
    Some(kit::project_card(
        theme,
        key,
        "Personal",
        personal_bots.len(),
        None,
        false,
        open,
        move |st: &mut State| st.toggle_sidebar_fold(&key_owned),
        body,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn project_card_el(
    s: &State,
    group: &SidebarGroup,
    project_bots: &[&Bot],
    sessions_by_id: &HashMap<&str, &Session>,
    running_by_owner: &HashMap<&str, usize>,
    now_ms: i64,
    theme: &Theme,
) -> El {
    let open = !s.sidebar.collapsed.contains(&group.key);
    let inline = inline_workspace(group);
    let branch = inline
        .and_then(|node| node.workspace.git.as_ref())
        .and_then(|g| g.branch.as_deref());
    let session_count: usize = group.workspaces.iter().map(|w| w.sessions.len()).sum();
    let empty = project_bots.is_empty()
        && session_count == 0
        && group.workspaces.iter().all(|w| w.children.is_empty());

    let mut body = col().w_full().min_w(0.0).gap(space::HAIR);

    if !project_bots.is_empty() {
        body = body.child(kit::section_heading(theme, "Bots"));
        let ordered = sort_by_order(project_bots, &s.sidebar.store.ui_state.bot_order, |b| {
            b.id.as_str()
        });
        for bot in ordered {
            let session = sessions_by_id.get(bot.session_id.as_str()).copied();
            let running = running_by_owner
                .get(bot.session_id.as_str())
                .copied()
                .unwrap_or(0);
            body = body.child(bot_row_el(s, bot, session, running, now_ms, theme));
        }
    }

    let mut all_sessions = Vec::new();
    let mut worktrees = Vec::new();
    for node in &group.workspaces {
        all_sessions.extend(node.sessions.iter());
        for child in &node.children {
            worktrees.push(child);
        }
    }

    if !all_sessions.is_empty() {
        body = body.child(kit::section_heading(theme, "Sessions"));
        let raw_sessions: Vec<Session> = all_sessions.into_iter().cloned().collect();
        let ordered = pinned_first(&raw_sessions);
        let more_key = group
            .workspaces
            .first()
            .map(|w| expanded_key(&w.workspace.id))
            .unwrap_or_default();
        let expanded = s.sidebar.collapsed.contains(&more_key);
        let visible_limit = if expanded {
            ordered.len()
        } else {
            DEFAULT_VISIBLE_SESSIONS
        };
        for session in ordered.iter().take(visible_limit) {
            body = body.child(session_row_el(s, session, now_ms, theme));
        }
        let hidden = ordered.len().saturating_sub(visible_limit);
        if hidden > 0 || (expanded && ordered.len() > DEFAULT_VISIBLE_SESSIONS) {
            let label = if expanded {
                "Show less".to_owned()
            } else {
                format!("Show {hidden} more")
            };
            let key_toggle = more_key.clone();
            body = body.child(kit::fold_line(
                theme,
                &format!("more-{}", group.key),
                &label,
                theme.faint,
                expanded,
                Some(move |st: &mut State| st.toggle_sidebar_fold(&key_toggle)),
            ));
        }
    }

    if !worktrees.is_empty() {
        body = body.child(kit::section_heading(theme, "Worktrees"));
        for wt in worktrees {
            body = body.child(worktree_row_el(s, wt, theme));
        }
    }

    let key_owned = group.key.clone();
    kit::project_card(
        theme,
        &group.key,
        &group.label,
        session_count,
        branch,
        empty,
        open,
        move |st: &mut State| st.toggle_sidebar_fold(&key_owned),
        body,
    )
}

pub struct SidebarMaps<'a> {
    pub personal: Vec<&'a Bot>,
    pub by_project: HashMap<String, Vec<&'a Bot>>,
    pub sessions_by_id: HashMap<&'a str, &'a Session>,
    pub running_by_owner: HashMap<&'a str, usize>,
    pub bot_session_ids: HashSet<&'a str>,
}

pub fn build_maps(s: &State) -> SidebarMaps<'_> {
    let (personal, by_project) = partition_bots(&s.bots);
    let mut sessions_by_id = HashMap::with_capacity(s.sidebar.store.sessions.len());
    let mut running_by_owner: HashMap<&str, usize> = HashMap::new();
    for session in &s.sidebar.store.sessions {
        sessions_by_id.insert(session.id.as_str(), session);
        if session.archived_at.is_none()
            && session.status == "running"
            && let Some(owner) = session.owner_session_id.as_deref()
        {
            *running_by_owner.entry(owner).or_default() += 1;
        }
    }
    let bot_session_ids: HashSet<&str> = s.bots.iter().map(|b| b.session_id.as_str()).collect();
    SidebarMaps {
        personal,
        by_project,
        sessions_by_id,
        running_by_owner,
        bot_session_ids,
    }
}
