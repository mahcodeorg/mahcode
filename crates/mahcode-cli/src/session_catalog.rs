//! Project-aware top-level session catalog for the TUI sidebar.

use std::collections::HashMap;

use mahcode_core::SystemEvent;
use mahcode_server::{ProjectRecord, SessionRecord};
use mahcode_tui::WsServerMessage;
use mahcode_tui::modals::SessionSummary;
use tokio::sync::mpsc::UnboundedSender;

use crate::error::CliError;

use super::get_json;

pub(super) async fn load(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<Vec<SessionSummary>, CliError> {
    let projects: Vec<ProjectRecord> =
        get_json(client, &format!("{base_url}/api/projects")).await?;
    let sessions: Vec<SessionRecord> =
        get_json(client, &format!("{base_url}/api/sessions")).await?;
    let project_paths: HashMap<String, String> = projects
        .into_iter()
        .map(|project| (project.id, project.path))
        .collect();
    let mut top_level: Vec<_> = sessions
        .into_iter()
        .filter(|session| session.parent_session_id.is_none())
        .collect();
    top_level.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    Ok(top_level
        .into_iter()
        .map(|session| SessionSummary {
            id: session.id,
            title: session.title.unwrap_or_default(),
            project: project_paths
                .get(&session.project_id)
                .cloned()
                .unwrap_or_else(|| session.project_id.clone()),
            status: format!("{:?}", session.status).to_lowercase(),
        })
        .collect())
}

/// Keep WebSocket status updates newer than an in-flight metadata fetch.
pub(super) fn preserve_live_statuses(sessions: &mut [SessionSummary], previous: &[SessionSummary]) {
    for session in sessions {
        if let Some(known) = previous.iter().find(|candidate| candidate.id == session.id) {
            session.status.clone_from(&known.status);
        }
    }
}

#[cfg(test)]
#[path = "session_catalog_tests.rs"]
mod tests;

/// True for metadata events that can add or rename a top-level session.
pub(super) fn should_refresh(message: &WsServerMessage) -> bool {
    matches!(
        message,
        WsServerMessage::Event(
            SystemEvent::SessionCreated { .. } | SystemEvent::SessionRenamed { .. }
        )
    )
}

/// Fetch the refreshed catalog without blocking the TUI event loop.
pub(super) fn request_refresh(
    sender: &UnboundedSender<Result<Vec<SessionSummary>, String>>,
    client: reqwest::Client,
    base_url: String,
) {
    let sender = sender.clone();
    tokio::spawn(async move {
        let result = load(&client, &base_url)
            .await
            .map_err(|error| error.to_string());
        let _ = sender.send(result);
    });
}
