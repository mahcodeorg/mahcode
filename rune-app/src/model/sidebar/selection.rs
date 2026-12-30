//! Multi-selection logic for sidebar session rows (`frontend/src/components/sidebar/selection.ts`).

use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionState {
    pub selected: HashSet<String>,
    pub anchor: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickModifiers {
    pub shift: bool,
    pub meta: bool,
    pub ctrl: bool,
}

impl ClickModifiers {
    pub fn any(self) -> bool {
        self.shift || self.meta || self.ctrl
    }
}

/// Computes the next sidebar selection state for a session row click.
/// - Shift+click selects the inclusive range between `anchor` (or `fallback_anchor`) and `clicked_id` in `ordered_ids`.
/// - Cmd/Ctrl+click toggles `clicked_id` in the selection set.
/// - Returns `None` for a plain click (caller should clear selection and open the session).
pub fn apply_row_click_selection(
    state: &SelectionState,
    clicked_id: &str,
    ordered_ids: &[String],
    modifiers: ClickModifiers,
    fallback_anchor: Option<&str>,
) -> Option<SelectionState> {
    if modifiers.shift {
        let anchor = state
            .anchor
            .as_deref()
            .or(fallback_anchor)
            .unwrap_or(clicked_id);
        let a_idx = ordered_ids.iter().position(|id| id == anchor);
        let b_idx = ordered_ids.iter().position(|id| id == clicked_id);
        let (Some(a), Some(b)) = (a_idx, b_idx) else {
            return Some(SelectionState {
                selected: HashSet::from([clicked_id.to_owned()]),
                anchor: Some(clicked_id.to_owned()),
            });
        };
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let selected = ordered_ids[start..=end].iter().cloned().collect();
        return Some(SelectionState {
            selected,
            anchor: Some(anchor.to_owned()),
        });
    }

    if modifiers.meta || modifiers.ctrl {
        let mut selected = state.selected.clone();
        if !selected.remove(clicked_id) {
            selected.insert(clicked_id.to_owned());
        }
        return Some(SelectionState {
            selected,
            anchor: Some(clicked_id.to_owned()),
        });
    }

    None
}
