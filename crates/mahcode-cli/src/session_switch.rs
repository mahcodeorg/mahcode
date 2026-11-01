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
}

pub(super) async fn load_session_history(
    client: &reqwest::Client,
    base_url: &str,
    session_id: SessionId,
) -> Result<SessionHistorySnapshot, CliError> {
    let messages = get_json::<Vec<MessageRecord>>(
        client,
        &format!("{base_url}/api/sessions/{session_id}/messages"),
    )
    .await?;
    let sessions = get_json::<Vec<SessionRecord>>(client, &format!("{base_url}/api/sessions"))
        .await
        .unwrap_or_default();
    let parent_status = sessions
        .iter()
        .find(|record| record.id == session_id)
        .map(|record| record.status);
    let children = sessions
        .into_iter()
        .filter(|record| record.parent_session_id == Some(session_id))
        .collect();
    Ok(SessionHistorySnapshot {
        messages,
        children,
        parent_status,
    })
}

pub(super) type HistoryLoadResult = (
    SessionId,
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
    refresh_git_branch(app);
    let load_history = explicit.is_some();
    app.session_history_loading = load_history;
    app.set_available_skills(Vec::new());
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
        let history_sender = switch_tx.clone();
        let history_client = client.clone();
        let history_url = base_url.to_string();
        tokio::spawn(async move {
            let result = load_session_history(&history_client, &history_url, session_id).await;
            let _ =
                history_sender.send((session_id, revision, HistoryLoadKind::SessionSwitch, result));
        });
    }
    skills.request(session_id);
}
