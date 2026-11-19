//! Shared session switch side effects for keyboard, mouse, and delete fallback.

use std::collections::HashMap;
use std::process::Command;

use mahcode_core::SessionId;
use mahcode_server::{MessageRecord, SessionRecord};
use mahcode_tui::{App, TuiWsSender, WsCommand, WsServerMessage};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::MahcodeConfig;
use crate::error::CliError;

use super::{apply_session_model, get_json, skill_refresh::SkillRefreshWorker};

/// Select a workspace for the local status line and refresh its git branch.
/// Tool execution remains scoped by the selected server session.
pub(super) fn sync_workspace(app: &mut App, project: &str) {
    if !project.trim().is_empty() {
        app.cwd = project.to_string();
    }
    refresh_git_branch(app);
}

pub(super) fn refresh_git_branch(app: &mut App) {
    app.git_branch.clear();
    if app.cwd.trim().is_empty() {
        return;
    }
    if let Ok(output) = Command::new("git")
        .arg("-C")
        .arg(&app.cwd)
        .args(["branch", "--show-current"])
        .output()
        && output.status.success()
        && let Ok(branch) = String::from_utf8(output.stdout)
    {
        app.git_branch = branch.trim().to_string();
    }
}

pub(super) fn history_refresh_after_subscribe(
    message: &WsServerMessage,
    active_session: Option<SessionId>,
) -> Option<SessionId> {
    match message {
        WsServerMessage::Subscribed {
            session_id: Some(session_id),
        } if Some(*session_id) == active_session => Some(*session_id),
        WsServerMessage::Event(mahcode_core::SystemEvent::SessionStatusChanged {
            session_id,
            status: mahcode_core::SessionStatus::Idle,
        }) if Some(*session_id) == active_session => Some(*session_id),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HistoryLoadKind {
    SessionSwitch,
    PostSubscribeReconciliation,
}

impl HistoryLoadKind {
    pub(super) fn sends_subscribe_after_load(self) -> bool {
        self == Self::SessionSwitch
    }
}

pub(super) struct SessionHistorySnapshot {
    pub(super) messages: Vec<MessageRecord>,
    pub(super) children: Vec<SessionRecord>,
    pub(super) parent_status: Option<mahcode_core::SessionStatus>,
    pub(super) parent_status_changed_at: Option<chrono::DateTime<chrono::Utc>>,
}

const TUI_HISTORY_PAGE_SIZE: usize = 80;

pub(super) async fn load_session_history(
    client: &reqwest::Client,
    base_url: &str,
    session_id: SessionId,
) -> Result<SessionHistorySnapshot, CliError> {
    let messages_url = format!(
        "{base_url}/api/sessions/{session_id}/messages?limit={}",
        TUI_HISTORY_PAGE_SIZE + 1
    );
    let sessions_url = format!("{base_url}/api/sessions");
    let mut last_error = None;
    for attempt in 0..3 {
        match load_stable_history_once(client, &sessions_url, &messages_url, session_id).await {
            Ok(Some(snapshot)) => return Ok(snapshot),
            Ok(None) => {
                last_error = Some(CliError::Tui(
                    "Session changed while loading history".into(),
                ))
            }
            Err(error) => last_error = Some(error),
        }
        if attempt < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
    Err(last_error.expect("at least one history attempt"))
}

async fn load_stable_history_once(
    client: &reqwest::Client,
    sessions_url: &str,
    messages_url: &str,
    session_id: SessionId,
) -> Result<Option<SessionHistorySnapshot>, CliError> {
    let before = get_json::<Vec<SessionRecord>>(client, sessions_url).await?;
    let mut messages = get_json::<Vec<MessageRecord>>(client, messages_url).await?;
    if messages.len() > TUI_HISTORY_PAGE_SIZE {
        let excess = messages.len() - TUI_HISTORY_PAGE_SIZE;
        messages.drain(..excess);
    }
    let after = get_json::<Vec<SessionRecord>>(client, sessions_url).await?;
    let before_parent = before.iter().find(|record| record.id == session_id);
    let after_parent = after.iter().find(|record| record.id == session_id);
    if !parent_status_stable(before_parent, after_parent) {
        return Ok(None);
    }
    let parent_status = after_parent.map(|record| record.status);
    let parent_status_changed_at = after_parent.and_then(|record| record.status_changed_at);
    let children = after
        .into_iter()
        .filter(|record| record.parent_session_id == Some(session_id))
        .collect();
    Ok(Some(SessionHistorySnapshot {
        messages,
        children,
        parent_status,
        parent_status_changed_at,
    }))
}

fn parent_status_stable(before: Option<&SessionRecord>, after: Option<&SessionRecord>) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => {
            before.status == after.status && before.status_changed_at == after.status_changed_at
        }
        (None, None) => true,
        _ => false,
    }
}

pub(super) fn schedule_history_load(
    app: &mut App,
    sender: &UnboundedSender<HistoryLoadResult>,
    client: &reqwest::Client,
    base_url: &str,
    session_id: SessionId,
    revision: u64,
    kind: HistoryLoadKind,
) {
    let input_generation = app.history_input_generation();
    let sequence = app.next_history_request();
    let sender = sender.clone();
    let client = client.clone();
    let base_url = base_url.to_owned();
    tokio::spawn(async move {
        let result = load_session_history(&client, &base_url, session_id).await;
        let _ = sender.send((
            session_id,
            revision,
            input_generation,
            sequence,
            kind,
            result,
        ));
    });
}

pub(super) fn history_input_changed(app: &App, captured: u64) -> bool {
    app.history_input_generation() != captured
}

pub(super) type HistoryLoadResult = (
    SessionId,
    u64,
    u64,
    u64,
    HistoryLoadKind,
    Result<SessionHistorySnapshot, CliError>,
);

#[cfg(test)]
#[path = "session_switch_tests.rs"]
mod tests;

pub(super) struct SessionSwitchContext<'a> {
    pub(super) subscribed_session: &'a mut Option<SessionId>,
    pub(super) sender: &'a TuiWsSender,
    pub(super) client: &'a reqwest::Client,
    pub(super) base_url: &'a str,
    pub(super) config: &'a MahcodeConfig,
    pub(super) pending_models: &'a HashMap<SessionId, String>,
    pub(super) model_tx: &'a UnboundedSender<(SessionId, Result<SessionRecord, CliError>)>,
    pub(super) switch_tx: &'a UnboundedSender<HistoryLoadResult>,
    pub(super) skills: &'a mut SkillRefreshWorker,
    pub(super) mcp_tx: &'a UnboundedSender<(SessionId, Vec<mahcode_tui::McpStatusRow>)>,
}

pub(super) fn process(app: &mut App, context: SessionSwitchContext<'_>) {
    let SessionSwitchContext {
        subscribed_session,
        sender,
        client,
        base_url,
        config,
        pending_models,
        model_tx,
        switch_tx,
        skills,
        mcp_tx,
    } = context;
    if app.active_session_id.is_none() {
        if subscribed_session.take().is_some() {
            sender.send(WsCommand::Subscribe { session_id: None });
        }
        return;
    }
    let explicit = app.pending_session_switch.take();
    let target = explicit.or_else(|| {
        (app.active_session_id != *subscribed_session)
            .then_some(app.active_session_id)
            .flatten()
    });
    let Some(session_id) = target else { return };
    if let Some(session) = app
        .available_sessions
        .iter()
        .find(|session| session.id == session_id)
    {
        super::project_session::remember_viewed(&session.project, session_id);
    }
    refresh_git_branch(app);
    let load_history = explicit.is_some();
    app.session_history_loading = load_history;
    app.set_available_skills(Vec::new());
    app.set_mcp_servers(Vec::new());
    let default_model = config
        .selected_model()
        .filter(|id| app.available_models.iter().any(|model| model.id == *id));
    let pending_model = pending_models.get(&session_id).map(String::as_str);
    apply_session_model(
        app,
        config.model_override.as_deref().or(pending_model),
        default_model,
    );
    *subscribed_session = Some(session_id);
    if !load_history {
        sender.send(WsCommand::Subscribe {
            session_id: Some(session_id),
        });
    }
    let model_sender = model_tx.clone();
    let model_client = client.clone();
    let model_url = base_url.to_string();
    tokio::spawn(async move {
        let result = get_json::<SessionRecord>(
            &model_client,
            &format!("{model_url}/api/sessions/{session_id}"),
        )
        .await;
        let _ = model_sender.send((session_id, result));
    });
    if load_history {
        let revision = app.session_view_revision();
        let input_generation = app.history_input_generation();
        let request_sequence = app.next_history_request();
        let history_sender = switch_tx.clone();
        let history_client = client.clone();
        let history_url = base_url.to_string();
        tokio::spawn(async move {
            let result = load_session_history(&history_client, &history_url, session_id).await;
            let _ = history_sender.send((
                session_id,
                revision,
                input_generation,
                request_sequence,
                HistoryLoadKind::SessionSwitch,
                result,
            ));
        });
    }
    skills.request(session_id);
    refresh_mcp(
        session_id,
        client.clone(),
        base_url.to_string(),
        mcp_tx.clone(),
    );
}

pub(super) fn refresh_mcp(
    session_id: SessionId,
    client: reqwest::Client,
    base_url: String,
    sender: UnboundedSender<(SessionId, Vec<mahcode_tui::McpStatusRow>)>,
) {
    tokio::spawn(async move {
        if let Ok(statuses) = get_json::<Vec<mahcode_server::mcp_client::McpServerStatus>>(
            &client,
            &format!("{base_url}/api/sessions/{session_id}/mcp"),
        )
        .await
        {
            let rows = statuses
                .into_iter()
                .map(|s| {
                    let active = s.status.to_lowercase().contains("connected");
                    mahcode_tui::McpStatusRow::new(s.name, s.status, active)
                })
                .collect();
            let _ = sender.send((session_id, rows));
        }
    });
}
