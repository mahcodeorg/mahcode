//! `DELETE /api/projects/{id}` — remove a project registration together
//! with every session that belongs to it.
//!
//! `sessions.project_id` is `NOT NULL REFERENCES projects(id) ON DELETE
//! CASCADE`, so a project cannot be unregistered while keeping its sessions:
//! the rows would cascade away and leave transcript files orphaned on disk.
//! The route therefore deletes each root session tree through the shared
//! [`crate::session_delete::delete_idle_session_tree`] helper (which removes
//! transcripts, child-control runners, and publishes `SessionDeleted`) and
//! only then drops the project row. Busy trees block the whole removal with
//! `409 Conflict` before anything is deleted. The project directory on disk
//! is never touched.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use mahcode_core::{SessionId, SessionStatus};
use serde::Serialize;

use crate::session_delete::{delete_idle_session_tree, has_registered_runner};
use crate::{AppState, ServerError, SessionRecord};

/// Body returned by a successful project deletion.
#[derive(Debug, Serialize)]
pub struct DeleteProjectResponse {
    /// The removed project id.
    pub id: String,
    /// Every session id deleted with it (roots and descendants).
    pub deleted_sessions: Vec<SessionId>,
}

/// Root sessions of a project: no parent, or a parent outside the project.
fn project_roots(sessions: &[SessionRecord]) -> Vec<SessionId> {
    let ids: HashSet<SessionId> = sessions.iter().map(|session| session.id).collect();
    sessions
        .iter()
        .filter(|session| {
            session
                .parent_session_id
                .is_none_or(|parent| !ids.contains(&parent))
        })
        .map(|session| session.id)
        .collect()
}

/// Reject the removal when any session tree in the project is busy, so a
/// conflict leaves the project and all of its sessions untouched.
fn ensure_idle(state: &AppState, roots: &[SessionId]) -> Result<(), ServerError> {
    for root in roots {
        let tree = state.db.list_session_tree(root)?;
        let ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
        let running = tree
            .iter()
            .any(|session| session.status == SessionStatus::Running);
        if running
            || state.db.has_pending_reaction_for_tree(&ids)?
            || has_registered_runner(state, *root, &ids)
        {
            return Err(ServerError::RunningSession(root.to_string()));
        }
    }
    Ok(())
}

/// `DELETE /api/projects/:id` — delete the project and all of its sessions.
pub(crate) async fn delete_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteProjectResponse>, ServerError> {
    if state.db.get_project_by_id(&id)?.is_none() {
        return Err(ServerError::NotFoundProject(id));
    }
    if state.db.is_personal_project(&id)? {
        return Err(ServerError::BadRequest(
            "this folder belongs to a personal bot; delete the bot instead".into(),
        ));
    }
    let deleted_sessions = delete_project_sessions(&state, &id).await?;
    state.db.delete_project(&id)?;
    state.terminals.kill_for_project(&id);
    Ok(Json(DeleteProjectResponse {
        id,
        deleted_sessions,
    }))
}

/// Delete every session of `id`, refusing while any of them is busy.
pub(crate) async fn delete_project_sessions(
    state: &AppState,
    id: &str,
) -> Result<Vec<mahcode_core::SessionId>, ServerError> {
    let roots = project_roots(&state.db.list_sessions(Some(id))?);
    ensure_idle(state, &roots)?;
    let mut deleted_sessions = Vec::new();
    for root in roots {
        match delete_idle_session_tree(state, root).await {
            Ok(ids) => deleted_sessions.extend(ids),
            // Already removed as part of another tree or concurrently.
            Err(ServerError::NotFoundSession(_)) => {}
            Err(error) => return Err(error),
        }
    }
    // A session created while the trees were being removed would otherwise
    // cascade away without its transcript; refuse instead.
    if let Some(late) = state.db.list_sessions(Some(id))?.first() {
        return Err(ServerError::RunningSession(late.id.to_string()));
    }
    Ok(deleted_sessions)
}
