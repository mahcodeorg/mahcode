//! Pure status, priority, bot role and count helpers ported from the web sidebar.

use serde_json::Value;

use crate::model::overview::types::Session;
use crate::model::types::Bot;

/// UI state vocabulary for sessions and workspaces, ordered highest priority first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionUiState {
    NeedsYou,
    Failed,
    Working,
    DoneUnread,
    Done,
    Idle,
}

pub const SESSION_UI_STATE_PRIORITY: [SessionUiState; 6] = [
    SessionUiState::NeedsYou,
    SessionUiState::Failed,
    SessionUiState::Working,
    SessionUiState::DoneUnread,
    SessionUiState::Done,
    SessionUiState::Idle,
];

impl SessionUiState {
    pub fn label(self) -> &'static str {
        match self {
            SessionUiState::NeedsYou => "Needs you",
            SessionUiState::Failed => "Failed",
            SessionUiState::Working => "Working",
            SessionUiState::DoneUnread => "Unread",
            SessionUiState::Done => "Done",
            SessionUiState::Idle => "Idle",
        }
    }

    pub fn priority_index(self) -> usize {
        SESSION_UI_STATE_PRIORITY
            .iter()
            .position(|&s| s == self)
            .unwrap_or(SESSION_UI_STATE_PRIORITY.len() - 1)
    }
}

/// Derive a session's UI state, checked in the web's order:
/// needs you, working, failed, unread, done, idle.
pub fn session_ui_state(session: &Session, has_turns: bool) -> SessionUiState {
    if session.attention().is_some() {
        return SessionUiState::NeedsYou;
    }
    if session.status == "running" {
        return SessionUiState::Working;
    }
    if session.status == "faulted" {
        return SessionUiState::Failed;
    }
    let unread_eligible = matches!(session.status.as_str(), "idle" | "completed" | "faulted");
    if session.unread && unread_eligible {
        return SessionUiState::DoneUnread;
    }
    if session.status == "completed" || (session.status == "idle" && has_turns) {
        return SessionUiState::Done;
    }
    SessionUiState::Idle
}

/// Roll up a slice of UI states to the highest-priority one.
pub fn rollup_workspace_state(states: &[SessionUiState]) -> SessionUiState {
    if states.is_empty() {
        return SessionUiState::Idle;
    }
    states
        .iter()
        .copied()
        .min_by_key(|s| s.priority_index())
        .unwrap_or(SessionUiState::Idle)
}

/// Roll up directly from session records belonging to a workspace. As on the web, a read idle
/// session counts as idle, not done.
pub fn rollup_sessions_state(sessions: &[Session]) -> SessionUiState {
    let states: Vec<SessionUiState> = sessions
        .iter()
        .map(|s| session_ui_state(s, false))
        .collect();
    rollup_workspace_state(&states)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotStatusTone {
    Accent,
    Working,
    Warn,
    Danger,
    Success,
    Compacted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotRowStatus {
    pub label: String,
    pub tone: BotStatusTone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotActivityState {
    Idle,
    Waiting,
    Running,
    Compacting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAvatarNotice {
    Attention,
    Unread,
}

pub fn attention_kind(attention: &Option<Value>) -> Option<&str> {
    match attention {
        Some(Value::String(s)) if !s.is_empty() => Some(s.as_str()),
        Some(Value::Object(map)) => map.get("kind").and_then(Value::as_str),
        _ => None,
    }
}

pub fn bot_avatar_notice(bot: &Bot, compacting: bool) -> Option<BotAvatarNotice> {
    if compacting || bot.running() {
        return None;
    }
    if attention_kind(&bot.attention).is_some() || bot.details.access_waiting > 0 {
        return Some(BotAvatarNotice::Attention);
    }
    if bot.unread {
        return Some(BotAvatarNotice::Unread);
    }
    None
}

pub fn bot_activity_state(
    bot: &Bot,
    running_managed_count: usize,
    compacting: bool,
) -> BotActivityState {
    if compacting || bot.compacting {
        return BotActivityState::Compacting;
    }
    if attention_kind(&bot.attention).is_some() {
        return BotActivityState::Waiting;
    }
    if bot.running() {
        return BotActivityState::Running;
    }
    if running_managed_count > 0 {
        return BotActivityState::Waiting;
    }
    BotActivityState::Idle
}

/// Short status word and colour tone on a bot row, or `None` when idle.
pub fn bot_row_status(
    bot: &Bot,
    running_managed_count: usize,
    compacting: bool,
) -> Option<BotRowStatus> {
    if compacting || bot.compacting {
        let label = if bot.summarizing {
            "Summarizing"
        } else {
            "Compacting…"
        };
        return Some(BotRowStatus {
            label: label.to_owned(),
            tone: BotStatusTone::Accent,
        });
    }
    if let Some(kind) = attention_kind(&bot.attention) {
        let label = if kind == "permission" {
            "Needs permission"
        } else {
            "Needs answer"
        };
        return Some(BotRowStatus {
            label: label.to_owned(),
            tone: BotStatusTone::Working,
        });
    }
    if bot.details.access_waiting > 0 {
        return Some(BotRowStatus {
            label: "Wants a folder".to_owned(),
            tone: BotStatusTone::Working,
        });
    }
    if bot.running() {
        return Some(BotRowStatus {
            label: "Working".to_owned(),
            tone: BotStatusTone::Accent,
        });
    }
    if bot.details.quota_blocked.is_some() {
        return Some(BotRowStatus {
            label: "Quota limit".to_owned(),
            tone: BotStatusTone::Warn,
        });
    }
    if bot.status == "faulted" {
        return Some(BotRowStatus {
            label: "Failed".to_owned(),
            tone: BotStatusTone::Danger,
        });
    }
    if running_managed_count > 0 {
        return Some(BotRowStatus {
            label: "Waiting".to_owned(),
            tone: BotStatusTone::Accent,
        });
    }
    if bot.unread {
        return Some(BotRowStatus {
            label: "New reply".to_owned(),
            tone: BotStatusTone::Success,
        });
    }
    if bot.details.compacted_since_read {
        return Some(BotRowStatus {
            label: "Compacted".to_owned(),
            tone: BotStatusTone::Compacted,
        });
    }
    None
}

fn plain_instruction_line(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return String::new();
    }
    let mut s = trimmed;
    loop {
        let next = s
            .strip_prefix("# ")
            .or_else(|| s.strip_prefix("## "))
            .or_else(|| s.strip_prefix("### "))
            .or_else(|| s.strip_prefix("> "))
            .or_else(|| s.strip_prefix("- "))
            .or_else(|| s.strip_prefix("* "))
            .or_else(|| s.strip_prefix("+ "));
        match next {
            Some(rest) => s = rest.trim_start(),
            None => break,
        }
    }
    let s = s.replace("**", "").replace("__", "").replace('`', "");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// First readable line of a bot's description, or its instructions if description is empty.
pub fn bot_role(bot: &Bot) -> Option<String> {
    let desc = bot.description.trim();
    if !desc.is_empty() {
        return Some(desc.lines().next().unwrap_or(desc).trim().to_owned());
    }
    let lines: Vec<&str> = bot.details.instructions.lines().collect();
    if let Some(body) = lines
        .iter()
        .filter(|l| !l.trim_start().starts_with('#'))
        .map(|l| plain_instruction_line(l))
        .find(|l| !l.is_empty())
    {
        return Some(body);
    }
    lines
        .iter()
        .map(|l| plain_instruction_line(l))
        .find(|l| !l.is_empty())
}

fn plural(count: u32, noun: &str) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// `2 sessions · 1 schedule`; zero counts are omitted.
pub fn bot_counts_text(managed_session_count: u32, schedule_count: u32) -> String {
    let mut parts = Vec::with_capacity(2);
    if managed_session_count > 0 {
        parts.push(plural(managed_session_count, "session"));
    }
    if schedule_count > 0 {
        parts.push(plural(schedule_count, "schedule"));
    }
    parts.join(" · ")
}
