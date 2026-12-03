//! Project-aware top-level session catalog for the TUI sidebar.

use std::collections::HashMap;

use mahcode_core::SystemEvent;
use mahcode_server::{ProjectRecord, SessionRecord};
use mahcode_tui::modals::SessionSummary;
use mahcode_tui::{App, WsServerMessage};
use tokio::sync::mpsc::UnboundedSender;

use crate::error::CliError;

use super::get_json;

pub(super) type RefreshResult = Result<(Vec<SessionSummary>, CatalogStatusSnapshot), String>;

#[derive(Clone, Debug)]
pub(super) struct CatalogStatusSnapshot {
    statuses: HashMap<mahcode_core::SessionId, String>,
    active_is_running: bool,
    status_event_revision: u64,
}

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
        .filter(|session| {
            session.parent_session_id.is_none()
                && session.owner_session_id.is_none()
                && session.archived_at.is_none()
        })
        .collect();
    top_level.sort_by_key(|left| std::cmp::Reverse(left.updated_at));
    Ok(top_level
        .into_iter()
        .map(|session| SessionSummary {
            id: session.id,
            title: session.title.unwrap_or_default(),
            project: project_paths
                .get(&session.project_id)
                .cloned()
                .unwrap_or_default(),
            status: format!("{:?}", session.status).to_lowercase(),
        })
        .collect())
}

/// Apply a server catalog refresh as the status source of truth.
fn status_snapshot(app: &App, status_event_revision: u64) -> CatalogStatusSnapshot {
    CatalogStatusSnapshot {
        statuses: app
            .available_sessions
            .iter()
            .map(|session| (session.id, session.status.clone()))
            .collect(),
        active_is_running: app.is_running,
        status_event_revision,
    }
}

pub(super) fn apply_refresh(
    app: &mut App,
    sessions: Vec<SessionSummary>,
    snapshot: &CatalogStatusSnapshot,
    current_status_event_revision: u64,
) {
    apply_refresh_with(
        app,
        sessions,
        snapshot,
        current_status_event_revision,
        |project, id| {
            super::project_session::remember_viewed(project, id);
        },
    );
}

fn apply_refresh_with(
    app: &mut App,
    mut sessions: Vec<SessionSummary>,
    snapshot: &CatalogStatusSnapshot,
    current_status_event_revision: u64,
    mut remember: impl FnMut(&str, mahcode_core::SessionId),
) {
    // The initial request may have failed; reveal the restored active session
    // when the first successful catalog arrives, but preserve later browsing.
    let reveal_restored = app.available_sessions.is_empty()
        && app.active_session_id.is_some()
        && app.sidebar_selected_session == app.active_session_id
        && sessions
            .iter()
            .any(|session| Some(session.id) == app.active_session_id);
    let newer_status_event = current_status_event_revision != snapshot.status_event_revision;
    for session in &mut sessions {
        let Some(previous_status) = snapshot.statuses.get(&session.id) else {
            continue;
        };
        let changed_since_request = newer_status_event
            || app
                .available_sessions
                .iter()
                .find(|current| current.id == session.id)
                .is_some_and(|current| current.status != *previous_status);
        if changed_since_request
            && let Some(current) = app
                .available_sessions
                .iter()
                .find(|current| current.id == session.id)
        {
            session.status.clone_from(&current.status);
        }
    }
    if !newer_status_event
        && app.is_running == snapshot.active_is_running
        && let Some(active) = app.active_session_id
    {
        let running = sessions
            .iter()
            .find(|session| session.id == active)
            .is_some_and(|session| session.status == "running");
        app.restore_parent_running_status(running);
    }
    // A newly created active session can precede its first catalog entry.
    // Persist it once that entry supplies the authoritative project path.
    if let Some(active) = newly_cataloged_active(app, &sessions) {
        remember(&active.project, active.id);
    }
    let selected_exists = app
        .sidebar_selected_session
        .is_some_and(|selected| sessions.iter().any(|session| session.id == selected));
    if !selected_exists {
        app.sidebar_selected_session = app
            .active_session_id
            .filter(|active| sessions.iter().any(|session| session.id == *active));
    }
    app.available_sessions = sessions;
    if reveal_restored {
        app.reveal_sidebar_selection();
    }
}

fn newly_cataloged_active<'a>(
    app: &App,
    sessions: &'a [SessionSummary],
) -> Option<&'a SessionSummary> {
    let id = app.active_session_id?;
    if app
        .available_sessions
        .iter()
        .any(|session| session.id == id && !session.project.trim().is_empty())
    {
        return None;
    }
    sessions
        .iter()
        .find(|session| session.id == id && !session.project.trim().is_empty())
}

#[cfg(test)]
#[path = "session_catalog_tests.rs"]
mod tests;

/// True for metadata events that can add, rename, archive, or remove a
/// top-level session.
pub(super) fn should_refresh(message: &WsServerMessage) -> bool {
    matches!(
        message,
        WsServerMessage::Event(
            SystemEvent::SessionCreated { .. }
                | SystemEvent::SessionRenamed { .. }
                | SystemEvent::SessionMetadataChanged { .. }
                | SystemEvent::SessionDeleted { .. }
        )
    )
}

/// Advance the in-flight refresh guard for lifecycle events and report
/// whether session metadata also requires a new catalog request.
pub(super) fn observe_message(status_event_revision: &mut u64, message: &WsServerMessage) -> bool {
    if matches!(
        message,
        WsServerMessage::Event(SystemEvent::SessionStatusChanged { .. })
    ) {
        *status_event_revision = status_event_revision.wrapping_add(1);
    }
    should_refresh(message)
}

/// Apply one asynchronous catalog result, logging fetch failures at debug
/// level so the TUI event loop remains responsive.
pub(super) fn apply_result(app: &mut App, result: RefreshResult, status_event_revision: u64) {
    match result {
        Ok((sessions, snapshot)) => {
            apply_refresh(app, sessions, &snapshot, status_event_revision);
        }
        Err(error) => tracing::debug!(%error, "could not refresh TUI session catalog"),
    }
}

/// Fetch the refreshed catalog without blocking the TUI event loop.
pub(super) fn request_refresh(
    sender: &UnboundedSender<RefreshResult>,
    client: reqwest::Client,
    base_url: String,
    app: &App,
    status_event_revision: u64,
) {
    let sender = sender.clone();
    let snapshot = status_snapshot(app, status_event_revision);
    tokio::spawn(async move {
        let result = load(&client, &base_url)
            .await
            .map(|sessions| (sessions, snapshot));
        let result = result.map_err(|error| error.to_string());
        let _ = sender.send(result);
    });
}

/// Periodically reconcile daemon state while any session appears to be
/// running; this repairs missed terminal status events without constant I/O.
pub(super) fn request_running_refresh(
    app: &App,
    sender: &UnboundedSender<RefreshResult>,
    client: reqwest::Client,
    base_url: String,
    status_event_revision: u64,
) {
    if app.is_running
        || app
            .available_sessions
            .iter()
            .any(|session| session.status == "running")
    {
        request_refresh(sender, client, base_url, app, status_event_revision);
    }
}
