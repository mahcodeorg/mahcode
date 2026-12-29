//! Which of a bot's managed sessions the sidebar shows under its row.
//!
//! Ported from `frontend/src/components/sidebar/botSessionRows.ts`.

use crate::model::overview::types::Session;

pub const MANAGED_SESSIONS_LIMIT: usize = 5;

/// Running, compacting, summarizing, failed (non-quota) or waiting on the user: shown even when
/// folded.
pub fn is_live_session(session: &Session) -> bool {
    let quota_fault = session.status == "faulted" && session.quota_blocked.is_some();
    session.status == "running"
        || (session.status == "faulted" && !quota_fault)
        || session.attention.is_some()
        || session.compacting
        || session.summarizing
}

/// Result of choosing which managed sessions to render under a bot row.
pub struct BotSessionRows<'a> {
    pub rows: Vec<&'a Session>,
    pub hidden_by_limit: usize,
    pub over_limit: bool,
}

/// Folded: live sessions and the open one. Expanded: those plus idle ones up to the limit, or
/// everything with `show_all`. `sessions` must already be sorted.
pub fn bot_session_rows<'a>(
    sessions: &'a [&'a Session],
    expanded: bool,
    show_all: bool,
    active_session_id: Option<&str>,
) -> BotSessionRows<'a> {
    let pinned = |s: &Session| Some(s.id.as_str()) == active_session_id || is_live_session(s);
    let pinned_count = sessions.iter().filter(|s| pinned(s)).count();
    let mut room = MANAGED_SESSIONS_LIMIT.saturating_sub(pinned_count);
    let limited: Vec<&'a Session> = sessions
        .iter()
        .copied()
        .filter(|s| {
            if pinned(s) {
                true
            } else if expanded && room > 0 {
                room -= 1;
                true
            } else {
                false
            }
        })
        .collect();
    let hidden_by_limit = sessions.len() - limited.len();
    let rows = if expanded && show_all {
        sessions.to_vec()
    } else {
        limited
    };
    BotSessionRows {
        rows,
        hidden_by_limit,
        over_limit: hidden_by_limit > 0,
    }
}

/// True when folding would hide something, so the bot row needs its expand control.
pub fn can_fold_sessions(sessions: &[&Session], active_session_id: Option<&str>) -> bool {
    sessions
        .iter()
        .any(|s| Some(s.id.as_str()) != active_session_id && !is_live_session(s))
}
