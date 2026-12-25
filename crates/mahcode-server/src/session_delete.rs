//! Non-cancelling deletion of an idle session tree, shared by the v1
//! `DELETE /api/v1/sessions/{id}` route and the TTL sweeper.

use mahcode_core::{SessionId, SessionStatus, SystemEvent};

use crate::{AppState, ServerError};

/// Delete `root` and every descendant subagent session, provided nothing in
/// the tree is busy. Busy means: any turn lock is held, any row is
/// `running`, a background reaction is pending, a cancellation token is
/// registered, or a child-control runner is still active. Busy trees are
/// rejected with [`ServerError::RunningSession`] and left untouched.
///
/// Returns the deleted ids, root first (descendants follow in tree order).
/// Transcript files are removed before rows so a filesystem failure leaves
/// the database intact for a retry; `SessionDeleted` is published for every
/// id, descendants first.
pub(crate) async fn delete_idle_session_tree(
    state: &AppState,
    root: SessionId,
) -> Result<Vec<SessionId>, ServerError> {
    let busy = || ServerError::RunningSession(root.to_string());
    let initial_tree = state.db.list_session_tree(&root)?;
    if initial_tree.is_empty() {
        return Err(ServerError::NotFoundSession(root.to_string()));
    }
    let mut initial_ids = initial_tree
        .iter()
        .map(|session| session.id)
        .collect::<Vec<_>>();
    initial_ids.sort_by_key(|session_id| session_id.to_string());
    let mut _guards = Vec::with_capacity(initial_ids.len());
    for descendant_id in &initial_ids {
        let guard = state
            .db
            .turn_lock(*descendant_id)
            .try_lock_owned()
            .map_err(|_| busy())?;
        _guards.push(guard);
    }
    let tree = state.db.list_session_tree(&root)?;
    let mut current_ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    current_ids.sort_by_key(|session_id| session_id.to_string());
    if current_ids != initial_ids
        || tree
            .iter()
            .any(|session| session.status == SessionStatus::Running)
        || state.db.has_pending_reaction_for_tree(&current_ids)?
        || has_registered_runner(state, root, &current_ids)
    {
        return Err(busy());
    }
    let session_ids = tree.iter().map(|session| session.id).collect::<Vec<_>>();
    let workspace_ids: std::collections::BTreeSet<String> = tree
        .iter()
        .filter_map(|session| session.workspace_id.clone())
        .collect();
    for descendant in &session_ids {
        state
            .todo_tools
            .write()
            .map_err(|_| ServerError::BadRequest("session tool state lock is unavailable".into()))?
            .remove(descendant);
        crate::browser_pin::clear_session_browser_pin(*descendant);
        crate::personal::engine_home::forget(&crate::daemon::default_data_dir(), *descendant);
        crate::utility_model::queue(state).remove_deleted(*descendant);
    }
    let transcript_mgr = state.transcript_mgr.clone();
    let delete_ids = session_ids.clone();
    tokio::task::spawn_blocking(move || transcript_mgr.delete_sessions(&delete_ids))
        .await
        .map_err(|err| ServerError::Io(std::io::Error::other(format!("transcript deletion task failed: {err}"))))??;
    state.db.delete_session(&root)?;
    for descendant in &session_ids {
        if let Ok(handle) = state.child_controls.get_authorized(root, *descendant) {
            let _ = state.child_controls.remove_if_current(&handle).await;
        }
    }
    for descendant in session_ids.iter().rev() {
        let _ = state.event_bus.publish(SystemEvent::SessionDeleted {
            session_id: *descendant,
        });
    }
    crate::routes_workspaces::cleanup_empty_managed_workspaces(state, workspace_ids).await;
    Ok(session_ids)
}

/// Whether a live runner (cancellation token or active child-control
/// runner) still belongs to the tree.
pub(crate) fn has_registered_runner(state: &AppState, root: SessionId, ids: &[SessionId]) -> bool {
    let registered = state
        .active_cancellations
        .read()
        .is_ok_and(|map| ids.iter().any(|session_id| map.contains_key(session_id)));
    registered
        || state
            .child_controls
            .list_authorized(root)
            .is_ok_and(|children| {
                children
                    .iter()
                    .any(|handle| crate::routes_session_meta::child_is_active(handle.state()))
            })
}
