//! Pure tab & binary split-pane layout model matching `frontend/src/layout/model.ts`.

mod node;
pub use node::LayoutNode;
pub mod ops;
pub mod pinned;
pub mod sync;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Server-side validation limits for `PUT /api/workspaces/{id}/layout`.
pub const MAX_BYTES: usize = 64 * 1024;
pub const MAX_GROUPS: usize = 16;
pub const MIN_RATIO: f64 = 0.1;
pub const MAX_RATIO: f64 = 0.9;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TabKind {
    Session,
    Terminal,
    Diff,
    File,
    Memories,
    Automations,
    Other(String),
}

impl TabKind {
    pub fn as_str(&self) -> &str {
        match self {
            TabKind::Session => "session",
            TabKind::Terminal => "terminal",
            TabKind::Diff => "diff",
            TabKind::File => "file",
            TabKind::Memories => "memories",
            TabKind::Automations => "automations",
            TabKind::Other(s) => s.as_str(),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            TabKind::Memories => "Memories",
            TabKind::Automations => "Automations",
            TabKind::Terminal => "Terminal",
            TabKind::Diff => "Diff",
            TabKind::File => "File",
            TabKind::Session => "Session",
            TabKind::Other(s) => s.as_str(),
        }
    }
}

impl Serialize for TabKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TabKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(match s.as_str() {
            "session" => TabKind::Session,
            "terminal" => TabKind::Terminal,
            "diff" => TabKind::Diff,
            "file" => TabKind::File,
            "memories" => TabKind::Memories,
            "automations" => TabKind::Automations,
            _ => TabKind::Other(s),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutTab {
    pub id: String,
    pub kind: TabKind,
    #[serde(rename = "ref")]
    pub ref_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    pub created_at: serde_json::Number,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: String,
    pub tab_ids: Vec<String>,
    pub active_tab_id: Option<String>,
    pub mru: Vec<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDir {
    Row,
    Column,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLayout {
    pub tabs: HashMap<String, LayoutTab>,
    pub groups: HashMap<String, TabGroup>,
    pub root: LayoutNode,
    pub active_group_id: String,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutDocument {
    pub workspace_id: String,
    pub revision: u64,
    pub layout: Option<WorkspaceLayout>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PutLayoutRequest {
    pub base_revision: u64,
    pub layout: WorkspaceLayout,
}

#[derive(Clone, Debug)]
pub struct OpenTabInput {
    pub id: String,
    pub kind: TabKind,
    pub ref_id: String,
    pub title: Option<String>,
    pub pinned: Option<bool>,
    pub created_at: Option<u64>,
}

impl OpenTabInput {
    pub fn session(id: impl Into<String>, session_id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: TabKind::Session,
            ref_id: session_id.into(),
            title: None,
            pinned: None,
            created_at: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchStep {
    A,
    B,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SplitOpts {
    pub ratio: Option<f64>,
    pub place_before: bool,
}

pub fn create_empty_layout(group_id: &str) -> WorkspaceLayout {
    let mut groups = HashMap::new();
    groups.insert(
        group_id.to_owned(),
        TabGroup {
            id: group_id.to_owned(),
            tab_ids: Vec::new(),
            active_tab_id: None,
            mru: Vec::new(),
            extra: serde_json::Map::new(),
        },
    );
    WorkspaceLayout {
        tabs: HashMap::new(),
        groups,
        root: LayoutNode::leaf(group_id),
        active_group_id: group_id.to_owned(),
        extra: serde_json::Map::new(),
    }
}

pub fn create_default_session_layout(
    session_id: &str,
    tab_id: &str,
    group_id: &str,
    now_ms: u64,
) -> WorkspaceLayout {
    let empty = create_empty_layout(group_id);
    open_tab(
        empty,
        OpenTabInput::session(tab_id, session_id),
        Some(group_id),
        now_ms,
    )
}

fn clamp_ratio(ratio: f64) -> f64 {
    ratio.clamp(MIN_RATIO, MAX_RATIO)
}

fn promote_mru(mru: &[String], tab_id: &str) -> Vec<String> {
    let mut next = Vec::with_capacity(mru.len() + 1);
    next.push(tab_id.to_owned());
    for id in mru {
        if id != tab_id {
            next.push(id.clone());
        }
    }
    next
}

/// Find a tab's owning group id, if any (deterministic order).
pub fn find_tab_group<'a>(layout: &'a WorkspaceLayout, tab_id: &str) -> Option<&'a str> {
    for group_id in list_leaf_groups(&layout.root) {
        if let Some((k, group)) = layout.groups.get_key_value(&group_id)
            && group.tab_ids.iter().any(|id| id == tab_id)
        {
            return Some(k.as_str());
        }
    }
    let mut keys: Vec<&String> = layout.groups.keys().collect();
    keys.sort();
    for k in keys {
        if layout.groups[k].tab_ids.iter().any(|id| id == tab_id) {
            return Some(k.as_str());
        }
    }
    None
}

/// Find an existing tab matching `(kind, ref_id)` across all groups (deterministic order).
/// Returns `(tab_id, group_id)`.
pub fn find_tab_by_ref<'a>(
    layout: &'a WorkspaceLayout,
    kind: &TabKind,
    ref_id: &str,
) -> Option<(&'a str, &'a str)> {
    for group_id in list_leaf_groups(&layout.root) {
        if let Some((gk, group)) = layout.groups.get_key_value(&group_id) {
            for tab_id in &group.tab_ids {
                if let Some(tab) = layout.tabs.get(tab_id)
                    && &tab.kind == kind
                    && tab.ref_id == ref_id
                {
                    return Some((tab_id.as_str(), gk.as_str()));
                }
            }
        }
    }
    let mut keys: Vec<&String> = layout.groups.keys().collect();
    keys.sort();
    for gk in keys {
        for tab_id in &layout.groups[gk].tab_ids {
            if let Some(tab) = layout.tabs.get(tab_id)
                && &tab.kind == kind
                && tab.ref_id == ref_id
            {
                return Some((tab_id.as_str(), gk.as_str()));
            }
        }
    }
    None
}

pub fn focus_group(mut layout: WorkspaceLayout, group_id: &str) -> WorkspaceLayout {
    if layout.groups.contains_key(group_id) && layout.active_group_id != group_id {
        layout.active_group_id = group_id.to_owned();
    }
    layout
}

pub fn activate_tab(mut layout: WorkspaceLayout, group_id: &str, tab_id: &str) -> WorkspaceLayout {
    let Some(group) = layout.groups.get_mut(group_id) else {
        return layout;
    };
    if !group.tab_ids.iter().any(|id| id == tab_id) {
        return layout;
    }
    group.active_tab_id = Some(tab_id.to_owned());
    group.mru = promote_mru(&group.mru, tab_id);
    layout.active_group_id = group_id.to_owned();
    layout
}

/// Open a tab in `target_group_id` (default: active group). If a tab with the same
/// `(kind, ref_id)` is already open, focuses it instead of duplicating.
pub fn open_tab(
    mut layout: WorkspaceLayout,
    input: OpenTabInput,
    target_group_id: Option<&str>,
    now_ms: u64,
) -> WorkspaceLayout {
    if let Some((tab_id, group_id)) = find_tab_by_ref(&layout, &input.kind, &input.ref_id) {
        let (tab_id, group_id) = (tab_id.to_owned(), group_id.to_owned());
        return activate_tab(layout, &group_id, &tab_id);
    }
    let group_id = target_group_id
        .filter(|id| layout.groups.contains_key(*id))
        .unwrap_or(&layout.active_group_id)
        .to_owned();
    let Some(group) = layout.groups.get_mut(&group_id) else {
        return layout;
    };
    let tab = LayoutTab {
        id: input.id.clone(),
        kind: input.kind,
        ref_id: input.ref_id,
        title: input.title,
        pinned: input.pinned,
        created_at: serde_json::Number::from(input.created_at.unwrap_or(now_ms)),
        extra: serde_json::Map::new(),
    };
    group.tab_ids.push(tab.id.clone());
    group.active_tab_id = Some(tab.id.clone());
    group.mru = promote_mru(&group.mru, &tab.id);
    layout.tabs.insert(tab.id.clone(), tab);
    layout.active_group_id = group_id;
    layout
}

fn remove_group_from_tree(node: LayoutNode, group_id: &str) -> Option<LayoutNode> {
    match node {
        LayoutNode::Leaf {
            group_id: id,
            extra,
        } => {
            if id == group_id {
                None
            } else {
                Some(LayoutNode::Leaf {
                    group_id: id,
                    extra,
                })
            }
        }
        LayoutNode::Split {
            dir,
            ratio,
            a,
            b,
            extra,
        } => {
            let a = remove_group_from_tree(*a, group_id);
            let b = remove_group_from_tree(*b, group_id);
            match (a, b) {
                (None, b) => b,
                (a, None) => a,
                (Some(a), Some(b)) => Some(LayoutNode::Split {
                    dir,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                    extra,
                }),
            }
        }
        LayoutNode::Other(val) => Some(LayoutNode::Other(val)),
    }
}

fn first_leaf_group_id(node: &LayoutNode) -> String {
    match node {
        LayoutNode::Leaf { group_id, .. } => group_id.clone(),
        LayoutNode::Split { a, .. } => first_leaf_group_id(a),
        LayoutNode::Other(_) => String::new(),
    }
}

/// Close a tab, selecting the next MRU tab in that group. When the last tab of
/// a non-sole group closes, the empty group collapses out of the split tree.
pub fn close_tab(mut layout: WorkspaceLayout, tab_id: &str) -> WorkspaceLayout {
    let Some(group_id) = find_tab_group(&layout, tab_id).map(str::to_owned) else {
        return layout;
    };
    let group_count = layout.groups.len();
    let Some(group) = layout.groups.get(&group_id) else {
        return layout;
    };
    let next_tab_ids: Vec<String> = group
        .tab_ids
        .iter()
        .filter(|id| id.as_str() != tab_id)
        .cloned()
        .collect();
    let next_mru: Vec<String> = group
        .mru
        .iter()
        .filter(|id| id.as_str() != tab_id)
        .cloned()
        .collect();
    layout.tabs.remove(tab_id);

    if next_tab_ids.is_empty()
        && group_count > 1
        && let Some(next_root) = remove_group_from_tree(layout.root.clone(), &group_id)
    {
        layout.groups.remove(&group_id);
        if layout.active_group_id == group_id {
            layout.active_group_id = first_leaf_group_id(&next_root);
        }
        layout.root = next_root;
        return layout;
    }

    if let Some(group) = layout.groups.get_mut(&group_id) {
        let next_active = if group.active_tab_id.as_deref() == Some(tab_id) {
            next_mru
                .first()
                .cloned()
                .or_else(|| next_tab_ids.first().cloned())
        } else {
            group.active_tab_id.clone()
        };
        group.tab_ids = next_tab_ids;
        group.active_tab_id = next_active;
        group.mru = next_mru;
    }
    layout
}

/// Remove a group that holds no tabs (no-op for the sole group or a non-empty one).
pub fn remove_empty_group(mut layout: WorkspaceLayout, group_id: &str) -> WorkspaceLayout {
    let Some(group) = layout.groups.get(group_id) else {
        return layout;
    };
    if !group.tab_ids.is_empty() || layout.groups.len() <= 1 {
        return layout;
    }
    let Some(root) = remove_group_from_tree(layout.root.clone(), group_id) else {
        return layout;
    };
    layout.groups.remove(group_id);
    if layout.active_group_id == group_id {
        layout.active_group_id = first_leaf_group_id(&root);
    }
    layout.root = root;
    layout
}

/// Move or reorder a tab into `target_group_id` at optional `index`.
pub fn move_tab(
    mut layout: WorkspaceLayout,
    tab_id: &str,
    target_group_id: &str,
    index: Option<usize>,
) -> WorkspaceLayout {
    let Some(source_group_id) = find_tab_group(&layout, tab_id).map(str::to_owned) else {
        return layout;
    };
    if !layout.groups.contains_key(target_group_id) {
        return layout;
    }

    if source_group_id == target_group_id {
        let group = layout.groups.get_mut(target_group_id).unwrap();
        let mut without: Vec<String> = group
            .tab_ids
            .iter()
            .filter(|id| id.as_str() != tab_id)
            .cloned()
            .collect();
        let insert_at = index.unwrap_or(without.len()).min(without.len());
        without.insert(insert_at, tab_id.to_owned());
        group.tab_ids = without;
        return layout;
    }

    let source = layout.groups.get(&source_group_id).unwrap();
    let next_source_ids: Vec<String> = source
        .tab_ids
        .iter()
        .filter(|id| id.as_str() != tab_id)
        .cloned()
        .collect();
    let next_source_mru: Vec<String> = source
        .mru
        .iter()
        .filter(|id| id.as_str() != tab_id)
        .cloned()
        .collect();
    let next_source_active = if source.active_tab_id.as_deref() == Some(tab_id) {
        next_source_mru
            .first()
            .cloned()
            .or_else(|| next_source_ids.first().cloned())
    } else {
        source.active_tab_id.clone()
    };

    if next_source_ids.is_empty()
        && let Some(collapsed) = remove_group_from_tree(layout.root.clone(), &source_group_id)
    {
        layout.root = collapsed;
        layout.groups.remove(&source_group_id);
    } else if let Some(source_mut) = layout.groups.get_mut(&source_group_id) {
        source_mut.tab_ids = next_source_ids;
        source_mut.active_tab_id = next_source_active;
        source_mut.mru = next_source_mru;
    }

    if let Some(target_mut) = layout.groups.get_mut(target_group_id) {
        let mut without: Vec<String> = target_mut
            .tab_ids
            .iter()
            .filter(|id| id.as_str() != tab_id)
            .cloned()
            .collect();
        let insert_at = index.unwrap_or(without.len()).min(without.len());
        without.insert(insert_at, tab_id.to_owned());
        target_mut.tab_ids = without;
        target_mut.active_tab_id = Some(tab_id.to_owned());
        target_mut.mru = promote_mru(&target_mut.mru, tab_id);
    }
    layout.active_group_id = target_group_id.to_owned();
    layout
}

fn replace_leaf_with_split(
    node: LayoutNode,
    target_group_id: &str,
    new_group_id: &str,
    dir: SplitDir,
    ratio: f64,
    place_before: bool,
) -> LayoutNode {
    match node {
        LayoutNode::Leaf { group_id, extra } => {
            if group_id != target_group_id {
                return LayoutNode::Leaf { group_id, extra };
            }
            let current = Box::new(LayoutNode::Leaf { group_id, extra });
            let fresh = Box::new(LayoutNode::leaf(new_group_id));
            let (a, b) = if place_before {
                (fresh, current)
            } else {
                (current, fresh)
            };
            LayoutNode::Split {
                dir,
                ratio: clamp_ratio(ratio),
                a,
                b,
                extra: serde_json::Map::new(),
            }
        }
        LayoutNode::Split {
            dir: d,
            ratio: r,
            a,
            b,
            extra,
        } => LayoutNode::Split {
            dir: d,
            ratio: r,
            a: Box::new(replace_leaf_with_split(
                *a,
                target_group_id,
                new_group_id,
                dir,
                ratio,
                place_before,
            )),
            b: Box::new(replace_leaf_with_split(
                *b,
                target_group_id,
                new_group_id,
                dir,
                ratio,
                place_before,
            )),
            extra,
        },
        LayoutNode::Other(val) => LayoutNode::Other(val),
    }
}

/// Split `target_group_id` into two groups along `dir`, creating `new_group_id`.
/// Returns `layout` unchanged if `MAX_GROUPS` would be exceeded.
pub fn split_group(
    mut layout: WorkspaceLayout,
    target_group_id: &str,
    new_group_id: &str,
    dir: SplitDir,
    opts: SplitOpts,
) -> WorkspaceLayout {
    if !layout.groups.contains_key(target_group_id)
        || layout.groups.contains_key(new_group_id)
        || layout.groups.len() >= MAX_GROUPS
    {
        return layout;
    }
    layout.root = replace_leaf_with_split(
        layout.root,
        target_group_id,
        new_group_id,
        dir,
        opts.ratio.unwrap_or(0.5),
        opts.place_before,
    );
    layout.active_group_id = new_group_id.to_owned();
    layout.groups.insert(
        new_group_id.to_owned(),
        TabGroup {
            id: new_group_id.to_owned(),
            tab_ids: Vec::new(),
            active_tab_id: None,
            mru: Vec::new(),
            extra: serde_json::Map::new(),
        },
    );
    layout
}

/// Update the ratio of a split node identified by its binary path (`BranchStep::A | B`).
pub fn set_split_ratio(
    mut layout: WorkspaceLayout,
    path: &[BranchStep],
    ratio: f64,
) -> WorkspaceLayout {
    fn update(node: LayoutNode, path: &[BranchStep], clamped: f64) -> LayoutNode {
        match node {
            LayoutNode::Leaf { .. } | LayoutNode::Other(_) => node,
            LayoutNode::Split {
                dir,
                ratio,
                a,
                b,
                extra,
            } => match path.split_first() {
                None => LayoutNode::Split {
                    dir,
                    ratio: clamped,
                    a,
                    b,
                    extra,
                },
                Some((BranchStep::A, rest)) => LayoutNode::Split {
                    dir,
                    ratio,
                    a: Box::new(update(*a, rest, clamped)),
                    b,
                    extra,
                },
                Some((BranchStep::B, rest)) => LayoutNode::Split {
                    dir,
                    ratio,
                    a,
                    b: Box::new(update(*b, rest, clamped)),
                    extra,
                },
            },
        }
    }
    let clamped = clamp_ratio(ratio);
    layout.root = update(layout.root, path, clamped);
    layout
}

/// Collect all leaf group IDs in visual (left-to-right, top-to-bottom) order.
pub fn list_leaf_groups(node: &LayoutNode) -> Vec<String> {
    match node {
        LayoutNode::Leaf { group_id, .. } => vec![group_id.clone()],
        LayoutNode::Split { a, b, .. } => {
            let mut out = list_leaf_groups(a);
            out.extend(list_leaf_groups(b));
            out
        }
        LayoutNode::Other(_) => Vec::new(),
    }
}

/// Groups touching the top-left and top-right corners of the split tree.
pub fn top_corner_groups(node: &LayoutNode) -> (&str, &str) {
    let mut left = node;
    while let LayoutNode::Split { a, .. } = left {
        left = a;
    }
    let mut right = node;
    while let LayoutNode::Split { dir, a, b, .. } = right {
        right = if *dir == SplitDir::Row { b } else { a };
    }
    let left_id = match left {
        LayoutNode::Leaf { group_id, .. } => group_id.as_str(),
        LayoutNode::Split { .. } | LayoutNode::Other(_) => "",
    };
    let right_id = match right {
        LayoutNode::Leaf { group_id, .. } => group_id.as_str(),
        LayoutNode::Split { .. } | LayoutNode::Other(_) => "",
    };
    (left_id, right_id)
}
