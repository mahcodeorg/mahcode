//! Session pin/archive metadata and full session deletion for the legacy
//! `/api/sessions/{id}` endpoints.

use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use mahcode_agent::ChildRunState;
use mahcode_core::{SessionId, SystemEvent};
use tokio::sync::OwnedMutexGuard;

use crate::routes::parse_session_id;
use crate::session_stop::cancel_tree;
use crate::{AppState, ServerError, SessionRecord};

/// How long `DELETE` waits for cancelled runners to wind down.
const DELETE_CANCEL_TIMEOUT: Duration = Duration::from_secs(10);
const DELETE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Apply optional pin/archive toggles to `session` and publish
/// [`SystemEvent::SessionMetadataChanged`] when anything was requested.
pub(crate) fn apply_session_flags(
    state: &AppState,
    session: &mut SessionRecord,
    pinned: Option<bool>,
    archived: Option<bool>,
) -> Result<(), ServerError> {
    if pinned.is_none() && archived.is_none() {
        return Ok(());
    }
    let flags = state
        .db
        .update_session_flags(&session.id, pinned, archived)?;
    let changed = flags.pinned_at != session.pinned_at || flags.archived_at != session.archived_at;
    session.pinned_at = flags.pinned_at;
    session.archived_at = flags.archived_at;
    if changed {
        let _ = state
            .event_bus
            .publish(SystemEvent::SessionMetadataChanged {
                session_id: session.id,
                pinned_at: flags.pinned_at,
                archived_at: flags.archived_at,
                workspace_id: None,
            });
    }
    Ok(())
}

/// `DELETE /api/sessions/:id` — cancel any active run in the session tree,
/// then delete the session, its descendants, and everything they own.
pub(crate) async fn delete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ServerError> {
    let workspace_ids = delete_session_no_cleanup(&state, &id).await?;
    crate::routes_workspaces::cleanup_empty_managed_workspaces(&state, workspace_ids).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_session_no_cleanup(
    state: &AppState,
    id: &str,
) -> Result<std::collections::BTreeSet<String>, ServerError> {
    let root = parse_session_id(id)?;
    let tree = state.db.list_session_tree(&root)?;
    if tree.is_empty() {
        return Err(ServerError::NotFoundSession(id.to_string()));
    }
    // Suppress watchdog/auto-reaction follow-ups while runners wind down.
    state
        .db
        .set_stop_latch(&root, crate::db::SessionStopSource::ManualUser)?;
    crate::session_wake::announce_deletion(state, &tree).await;
    cancel_tree(state, root, &tree).await;
    let (tree, _guards) = wait_until_quiescent(state, root, id).await?;
    let ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    let workspace_ids: std::collections::BTreeSet<String> = tree
        .iter()
        .filter_map(|session| session.workspace_id.clone())
        .collect();
    let worktrees: Vec<(String, String)> = tree
        .iter()
        .filter_map(|session| {
            let working_dir = session.working_dir.clone()?;
            let project = state.db.get_project_by_id(&session.project_id).ok().flatten()?;
            Some((project.path, working_dir))
        })
        .collect();
    // Remove files first: a filesystem error leaves all rows intact so the
    // same deletion can be retried safely.
    state.transcript_mgr.delete_sessions(&ids)?;
    state.db.delete_session_unchecked(&root)?;
    for (project_path, working_dir) in worktrees {
        crate::routes_git::cleanup_session_worktree(&state.db, &project_path, &working_dir).await;
    }
    {
        let mut todos = state.todo_tools.write().map_err(|_| {
            ServerError::BadRequest("session tool state lock is unavailable".into())
        })?;
        let mut cancellations = state
            .active_cancellations
            .write()
            .map_err(|_| ServerError::BadRequest("cancellation lock is unavailable".into()))?;
        for session_id in &ids {
            todos.remove(session_id);
            cancellations.remove(session_id);
            crate::browser_pin::clear_session_browser_pin(*session_id);
        }
    }
    for session_id in &ids {
        if *session_id != root
            && let Ok(handle) = state.child_controls.get_authorized(root, *session_id)
        {
            let _ = state.child_controls.remove_if_current(&handle).await;
        }
    }
    // Descendants first so clients never hold an orphaned child row.
    for session_id in ids.iter().rev() {
        let _ = state.event_bus.publish(SystemEvent::SessionDeleted {
            session_id: *session_id,
        });
    }
    Ok(workspace_ids)
}

pub(crate) fn child_is_active(state: ChildRunState) -> bool {
    matches!(
        state,
        ChildRunState::Starting | ChildRunState::Running | ChildRunState::Restarting
    )
}

/// Wait until every session in the tree has released its turn lock and no
/// runner remains registered, returning the settled tree with locks held.
async fn wait_until_quiescent(
    state: &AppState,
    root: SessionId,
    id: &str,
) -> Result<(Vec<SessionRecord>, Vec<OwnedMutexGuard<()>>), ServerError> {
    let deadline = tokio::time::Instant::now() + DELETE_CANCEL_TIMEOUT;
    loop {
        let tree = state.db.list_session_tree(&root)?;
        if tree.is_empty() {
            return Err(ServerError::NotFoundSession(id.to_string()));
        }
        if let Some(guards) = try_lock_tree(state, root, &tree) {
            return Ok((tree, guards));
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(ServerError::RunningSession(id.to_string()));
        }
        // Runners that started after the first sweep are cancelled too.
        cancel_tree(state, root, &tree).await;
        tokio::time::sleep(DELETE_POLL_INTERVAL).await;
    }
}

fn try_lock_tree(
    state: &AppState,
    root: SessionId,
    tree: &[SessionRecord],
) -> Option<Vec<OwnedMutexGuard<()>>> {
    let mut ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    ids.sort_by_key(|session_id| session_id.to_string());
    let mut guards = Vec::with_capacity(ids.len());
    for session_id in &ids {
        guards.push(state.db.turn_lock(*session_id).try_lock_owned().ok()?);
    }
    let registered = {
        let map = state
            .active_cancellations
            .read()
            .expect("cancellation lock poisoned");
        ids.iter().any(|session_id| map.contains_key(session_id))
    };
    let child_running = state
        .child_controls
        .list_authorized(root)
        .is_ok_and(|children| {
            children
                .iter()
                .any(|handle| child_is_active(handle.state()))
        });
    // A `running` row with no lock, token, or live child is a stale crash
    // leftover; it is safe to delete.
    (!registered && !child_running).then_some(guards)
}
