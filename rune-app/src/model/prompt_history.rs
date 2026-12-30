//! Prompt history navigation with Up/Down arrows, mirroring
//! `frontend/src/components/session/promptHistory.ts`.

pub const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavState {
    pub index: Option<usize>,
    pub draft: String,
}

/// Appends a submitted prompt (trimmed, non-empty, deduplicated against the most recent entry,
/// capped at `MAX_HISTORY`).
pub fn push_prompt_history(history: &mut Vec<String>, prompt: &str) {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return;
    }
    if history.last().map(String::as_str) == Some(trimmed) {
        return;
    }
    history.push(trimmed.to_owned());
    if history.len() > MAX_HISTORY {
        let excess = history.len() - MAX_HISTORY;
        history.drain(..excess);
    }
}

/// Whether ArrowUp should step into prompt history (empty buffer, caret at start, or already
/// navigating history).
pub fn can_step_history_up(
    text: &str,
    anchor: usize,
    focus: usize,
    nav: &HistoryNavState,
) -> bool {
    text.is_empty() || (anchor == 0 && focus == 0) || nav.index.is_some()
}

/// Whether ArrowDown should step forward in prompt history (currently navigating, and caret at
/// start or end, or anywhere while navigating).
pub fn can_step_history_down(
    text: &str,
    anchor: usize,
    focus: usize,
    nav: &HistoryNavState,
) -> bool {
    nav.index.is_some()
        && ((anchor == 0 && focus == 0) || (anchor == text.len() && focus == text.len()))
}

pub fn step_history_up(
    history: &[String],
    nav: &HistoryNavState,
    current_text: &str,
) -> Option<(String, HistoryNavState)> {
    if history.is_empty() {
        return None;
    }
    let draft = match nav.index {
        None => current_text.to_owned(),
        Some(_) => nav.draft.clone(),
    };
    let idx = match nav.index {
        None => history.len() - 1,
        Some(i) => i.saturating_sub(1),
    };
    Some((
        history[idx].clone(),
        HistoryNavState {
            index: Some(idx),
            draft,
        },
    ))
}

pub fn step_history_down(
    history: &[String],
    nav: &HistoryNavState,
) -> Option<(String, HistoryNavState)> {
    let idx = nav.index?;
    if idx + 1 < history.len() {
        let next = idx + 1;
        Some((
            history[next].clone(),
            HistoryNavState {
                index: Some(next),
                draft: nav.draft.clone(),
            },
        ))
    } else {
        Some((
            nav.draft.clone(),
            HistoryNavState {
                index: None,
                draft: String::new(),
            },
        ))
    }
}
