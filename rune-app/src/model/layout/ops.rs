//! Pure layout operations behind the workspace tab/split shell (`frontend/src/workspace/layoutOps.ts`).

use std::collections::HashSet;

use super::{
    LayoutTab, OpenTabInput, SplitDir, SplitOpts, TabKind, WorkspaceLayout, activate_tab,
    close_tab, find_tab_by_ref, focus_group, list_leaf_groups, move_tab, open_tab,
    remove_empty_group, split_group,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedTab {
    pub kind: TabKind,
    pub ref_id: String,
}

#[derive(Clone, Debug)]
pub struct NewIds {
    pub tab_id: String,
    pub group_id: String,
}

impl NewIds {
    pub fn new(tab_id: impl Into<String>, group_id: impl Into<String>) -> Self {
        Self {
            tab_id: tab_id.into(),
            group_id: group_id.into(),
        }
    }
}

/// The active tab of `layout.active_group_id`, when it is a session.
pub fn focused_session_id(layout: Option<&WorkspaceLayout>) -> Option<&str> {
    let layout = layout?;
    let group = layout.groups.get(&layout.active_group_id)?;
    let tab_id = group.active_tab_id.as_deref()?;
    let tab = layout.tabs.get(tab_id)?;
    (tab.kind == TabKind::Session).then_some(tab.ref_id.as_str())
}

/// The kind of the focused group's active tab, if any.
pub fn focused_tab_kind(layout: Option<&WorkspaceLayout>) -> Option<TabKind> {
    let layout = layout?;
    let group = layout.groups.get(&layout.active_group_id)?;
    let tab_id = group.active_tab_id.as_deref()?;
    layout.tabs.get(tab_id).map(|t| t.kind.clone())
}

pub fn tab_count(layout: Option<&WorkspaceLayout>) -> usize {
    layout.map_or(0, |l| l.tabs.len())
}

/// True when a workspace layout can render the desktop tab shell (even when only pinned tabs remain).
pub fn has_tab_shell(layout: Option<&WorkspaceLayout>, pinned_count: usize) -> bool {
    layout.is_some() && (tab_count(layout) > 0 || pinned_count > 0)
}

pub fn session_refs(layout: &WorkspaceLayout) -> Vec<&str> {
    layout
        .tabs
        .values()
        .filter(|t| t.kind == TabKind::Session)
        .map(|t| t.ref_id.as_str())
        .collect()
}

/// Open a session: focus its tab when it already exists anywhere, else add it to
/// `group_id` (default the focused group) or, with `split`, to a new group on the right.
pub fn open_session_op(
    layout: WorkspaceLayout,
    session_id: &str,
    ids: NewIds,
    split: bool,
    group_id: Option<&str>,
    now_ms: u64,
) -> WorkspaceLayout {
    if find_tab_by_ref(&layout, &TabKind::Session, session_id).is_some() {
        return open_tab(
            layout,
            OpenTabInput::session(ids.tab_id, session_id),
            None,
            now_ms,
        );
    }
    let input = OpenTabInput::session(ids.tab_id, session_id);
    if split {
        let active = layout.active_group_id.clone();
        let before_count = layout.groups.len();
        let next = split_group(
            layout,
            &active,
            &ids.group_id,
            SplitDir::Row,
            SplitOpts::default(),
        );
        if next.groups.len() != before_count {
            return open_tab(next, input, Some(&ids.group_id), now_ms);
        }
        return open_tab(next, input, group_id, now_ms);
    }
    open_tab(layout, input, group_id, now_ms)
}

fn is_pinned_session(
    tab: Option<&LayoutTab>,
    pinned_session_ids: Option<&HashSet<String>>,
) -> bool {
    let Some(tab) = tab else {
        return false;
    };
    if tab.kind != TabKind::Session {
        return false;
    }
    tab.pinned.unwrap_or(false) || pinned_session_ids.is_some_and(|set| set.contains(&tab.ref_id))
}

/// Open a session in the single preview slot: focus it if already open anywhere,
/// otherwise replace the existing unpinned session tab in the target group in place
/// instead of piling up tabs. Explicit `split: true` still opens a new split pane.
pub fn replace_preview_session_op(
    mut layout: WorkspaceLayout,
    session_id: &str,
    ids: NewIds,
    split: bool,
    group_id: Option<&str>,
    pinned_session_ids: Option<&HashSet<String>>,
    now_ms: u64,
) -> WorkspaceLayout {
    if split {
        return open_session_op(layout, session_id, ids, true, group_id, now_ms);
    }
    if let Some((tab_id, gid)) = find_tab_by_ref(&layout, &TabKind::Session, session_id) {
        let (tab_id, gid) = (tab_id.to_owned(), gid.to_owned());
        return activate_tab(layout, &gid, &tab_id);
    }
    let gid = group_id
        .filter(|id| layout.groups.contains_key(*id))
        .unwrap_or(&layout.active_group_id)
        .to_owned();
    let Some(group) = layout.groups.get(&gid) else {
        return layout;
    };

    let active_tab = group
        .active_tab_id
        .as_deref()
        .and_then(|tid| layout.tabs.get(tid));
    let replace_id = if let Some(tab) = active_tab
        && tab.kind == TabKind::Session
        && !is_pinned_session(Some(tab), pinned_session_ids)
    {
        Some(tab.id.clone())
    } else {
        group
            .tab_ids
            .iter()
            .rev()
            .find(|tid| {
                let t = layout.tabs.get(tid.as_str());
                t.is_some_and(|tab| {
                    tab.kind == TabKind::Session
                        && !is_pinned_session(Some(tab), pinned_session_ids)
                })
            })
            .cloned()
    };

    let Some(replace_id) = replace_id else {
        return open_tab(
            layout,
            OpenTabInput::session(ids.tab_id, session_id),
            Some(&gid),
            now_ms,
        );
    };

    if let Some(tab) = layout.tabs.get_mut(&replace_id) {
        tab.kind = TabKind::Session;
        tab.ref_id = session_id.to_owned();
        tab.title = None;
        tab.pinned = Some(false);
        tab.created_at = serde_json::Number::from(now_ms);
    }
    layout.active_group_id = gid.clone();
    if let Some(group) = layout.groups.get_mut(&gid) {
        group.active_tab_id = Some(replace_id.clone());
        let mut next_mru = Vec::with_capacity(group.mru.len() + 1);
        next_mru.push(replace_id.clone());
        for id in &group.mru {
            if id != &replace_id {
                next_mru.push(id.clone());
            }
        }
        group.mru = next_mru;
    }
    layout
}

/// Open a terminal as its own tab in the focused group (or `group_id`) and focus it.
pub fn open_terminal_op(
    layout: WorkspaceLayout,
    terminal_id: &str,
    ids: NewIds,
    title: Option<&str>,
    group_id: Option<&str>,
    now_ms: u64,
) -> WorkspaceLayout {
    if find_tab_by_ref(&layout, &TabKind::Terminal, terminal_id).is_some() {
        return open_tab(
            layout,
            OpenTabInput {
                id: ids.tab_id,
                kind: TabKind::Terminal,
                ref_id: terminal_id.to_owned(),
                title: None,
                pinned: None,
                created_at: None,
            },
            None,
            now_ms,
        );
    }
    open_tab(
        layout,
        OpenTabInput {
            id: ids.tab_id,
            kind: TabKind::Terminal,
            ref_id: terminal_id.to_owned(),
            title: title.map(str::to_owned),
            pinned: None,
            created_at: None,
        },
        group_id,
        now_ms,
    )
}

/// Open (or focus if already open) a built-in panel/view tab (`memories` or `automations`).
pub fn open_view_tab_op(
    layout: WorkspaceLayout,
    kind: TabKind,
    ids: NewIds,
    title: Option<&str>,
    group_id: Option<&str>,
    now_ms: u64,
) -> WorkspaceLayout {
    let ref_id = match kind {
        TabKind::Memories => "memories",
        TabKind::Automations => "automations",
        _ => return layout,
    };
    if let Some((tab_id, gid)) = find_tab_by_ref(&layout, &kind, ref_id) {
        let (tab_id, gid) = (tab_id.to_owned(), gid.to_owned());
        return activate_tab(layout, &gid, &tab_id);
    }
    let default_title = title.unwrap_or_else(|| kind.label()).to_owned();
    open_tab(
        layout,
        OpenTabInput {
            id: ids.tab_id,
            kind,
            ref_id: ref_id.to_owned(),
            title: Some(default_title),
            pinned: None,
            created_at: None,
        },
        group_id,
        now_ms,
    )
}

/// Split the focused group into a new empty, focused group.
pub fn split_focused_op(layout: WorkspaceLayout, dir: SplitDir, group_id: &str) -> WorkspaceLayout {
    let active = layout.active_group_id.clone();
    split_group(layout, &active, group_id, dir, SplitOpts::default())
}

/// Move a tab into a fresh group split off its own group (needs a sibling tab to stay behind).
pub fn split_tab_op(
    layout: WorkspaceLayout,
    tab_id: &str,
    dir: SplitDir,
    group_id: &str,
) -> WorkspaceLayout {
    let Some(source_id) = layout
        .groups
        .values()
        .find(|g| g.tab_ids.iter().any(|id| id == tab_id) && g.tab_ids.len() >= 2)
        .map(|g| g.id.clone())
    else {
        return layout;
    };
    let before_count = layout.groups.len();
    let split = split_group(layout, &source_id, group_id, dir, SplitOpts::default());
    if split.groups.len() == before_count {
        return split;
    }
    move_tab(split, tab_id, group_id, None)
}

/// Close the focused group's active tab, or drop the focused group when it is empty.
pub fn close_focused_op(layout: WorkspaceLayout) -> WorkspaceLayout {
    let Some(group) = layout.groups.get(&layout.active_group_id) else {
        return layout;
    };
    if let Some(active_tab_id) = group.active_tab_id.clone() {
        close_tab(layout, &active_tab_id)
    } else {
        let gid = group.id.clone();
        remove_empty_group(layout, &gid)
    }
}

/// Close every tab of a session (the session was deleted).
pub fn close_session_op(mut layout: WorkspaceLayout, session_id: &str) -> WorkspaceLayout {
    let tab_ids: Vec<String> = layout
        .tabs
        .values()
        .filter(|t| t.kind == TabKind::Session && t.ref_id == session_id)
        .map(|t| t.id.clone())
        .collect();
    for tid in tab_ids {
        layout = close_tab(layout, &tid);
    }
    layout
}

pub fn cycle_group_op(layout: WorkspaceLayout, delta: isize) -> WorkspaceLayout {
    let order = list_leaf_groups(&layout.root);
    if order.is_empty() {
        return layout;
    }
    let Some(at) = order.iter().position(|id| id == &layout.active_group_id) else {
        return layout;
    };
    let len = order.len() as isize;
    let next_idx = ((at as isize + delta).rem_euclid(len)) as usize;
    let next = order[next_idx].clone();
    focus_group(layout, &next)
}

pub fn cycle_tab_op(layout: WorkspaceLayout, delta: isize) -> WorkspaceLayout {
    let Some(group) = layout.groups.get(&layout.active_group_id) else {
        return layout;
    };
    if group.tab_ids.len() < 2 {
        return layout;
    }
    let at = group
        .active_tab_id
        .as_deref()
        .and_then(|aid| group.tab_ids.iter().position(|id| id == aid))
        .map(|i| i as isize)
        .unwrap_or(-1);
    let len = group.tab_ids.len() as isize;
    let next_idx = ((at + delta).rem_euclid(len)) as usize;
    let gid = group.id.clone();
    let next_tid = group.tab_ids[next_idx].clone();
    activate_tab(layout, &gid, &next_tid)
}

/// The tab to remember for "reopen closed tab", if `tab_id` is a session tab.
pub fn closed_tab_of(layout: &WorkspaceLayout, tab_id: &str) -> Option<ClosedTab> {
    let tab = layout.tabs.get(tab_id)?;
    (tab.kind == TabKind::Session).then(|| ClosedTab {
        kind: TabKind::Session,
        ref_id: tab.ref_id.clone(),
    })
}
