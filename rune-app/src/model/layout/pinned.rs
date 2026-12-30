//! Pure helpers for the global, server-synced pinned tabs list (`frontend/src/tabs/pinnedTabs.ts`).

use crate::model::sidebar::types::PinnedTabItem;

pub const PINNED_TABS_MAX_ITEMS: usize = 50;

pub fn find_pinned_tab<'a>(
    list: &'a [PinnedTabItem],
    kind: &str,
    ref_id: &str,
) -> Option<&'a PinnedTabItem> {
    list.iter()
        .find(|item| item.kind_str() == kind && item.target_str() == ref_id)
}

pub fn is_tab_pinned(list: &[PinnedTabItem], kind: &str, ref_id: &str) -> bool {
    find_pinned_tab(list, kind, ref_id).is_some()
}

/// Create a stable `PinnedTabItem` for a session (`pin:session:<sessionId>`).
pub fn create_session_pinned_tab(
    session_id: &str,
    title: Option<&str>,
    workspace_id: Option<&str>,
    project_id: Option<&str>,
) -> PinnedTabItem {
    let label = title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled session");
    PinnedTabItem {
        id: format!("pin:session:{session_id}"),
        kind: Some("session".to_owned()),
        target: Some(session_id.to_owned()),
        title: Some(label.to_owned()),
        workspace_id: workspace_id.filter(|s| !s.is_empty()).map(str::to_owned),
        project_id: project_id.filter(|s| !s.is_empty()).map(str::to_owned),
        extra: serde_json::Map::new(),
    }
}

/// Pin an item into the ordered list at an optional `index` (default: end).
/// If `(kind, ref)` is already pinned: moves it to `index` when provided, else returns `list` unchanged.
pub fn pin_tab(
    list: &[PinnedTabItem],
    item: PinnedTabItem,
    index: Option<usize>,
) -> Vec<PinnedTabItem> {
    if let Some(existing_idx) = list
        .iter()
        .position(|t| t.kind_str() == item.kind_str() && t.target_str() == item.target_str())
    {
        return match index {
            None => list.to_vec(),
            Some(idx) => reorder_pinned_tab(list, &list[existing_idx].id, idx),
        };
    }
    if list.len() >= PINNED_TABS_MAX_ITEMS {
        return list.to_vec();
    }
    let mut next = list.to_vec();
    let insert_at = index.unwrap_or(next.len()).min(next.len());
    next.insert(insert_at, item);
    next
}

/// Remove a pinned tab by id.
pub fn unpin_tab(list: &[PinnedTabItem], id: &str) -> Vec<PinnedTabItem> {
    list.iter().filter(|t| t.id != id).cloned().collect()
}

/// Remove any pinned tab referencing a deleted session.
pub fn remove_pinned_session(list: &[PinnedTabItem], session_id: &str) -> Vec<PinnedTabItem> {
    list.iter()
        .filter(|t| !(t.kind_str() == "session" && t.target_str() == session_id))
        .cloned()
        .collect()
}

/// Move a pinned tab (`id`) to `target_index` in the list.
pub fn reorder_pinned_tab(
    list: &[PinnedTabItem],
    id: &str,
    target_index: usize,
) -> Vec<PinnedTabItem> {
    let Some(from) = list.iter().position(|t| t.id == id) else {
        return list.to_vec();
    };
    let mut next = list.to_vec();
    let item = next.remove(from);
    let insert_at = target_index.min(next.len());
    next.insert(insert_at, item);
    next
}

pub fn tab_kind_label(kind: &str) -> &'static str {
    match kind {
        "memories" => "Memories",
        "automations" => "Automations",
        "terminal" => "Terminal",
        "diff" => "Diff",
        "file" => "File",
        _ => "Session",
    }
}
