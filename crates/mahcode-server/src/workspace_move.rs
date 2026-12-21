//! Moving a session between workspaces in the same project (§4.5).

use mahcode_core::SessionStatus;

use crate::AppState;
use crate::db::SessionRecord;
use crate::error::ServerError;

/// Move `session` to `target_workspace_id` when not running and within the same
/// project, updating both `workspace_id` and `working_dir`.
pub fn apply_workspace_move(
    state: &AppState,
    session: &mut SessionRecord,
    target_workspace_id: Option<&str>,
) -> Result<(), ServerError> {
    let Some(target_id) = target_workspace_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    if session.workspace_id.as_deref() == Some(target_id) {
        return Ok(());
    }
    if session.status == SessionStatus::Running {
        return Err(ServerError::SessionBusy(format!(
            "session {} is running and cannot move workspaces",
            session.id
        )));
    }
    let target = state
        .db
        .get_workspace(target_id)?
        .ok_or_else(|| ServerError::BadRequest(format!("workspace not found: {target_id}")))?;
    if target.project_id != session.project_id {
        return Err(ServerError::BadRequest(format!(
            "workspace {target_id} belongs to project {}, not {}",
            target.project_id, session.project_id
        )));
    }

    state
        .db
        .assign_session_to_workspace(&session.id, &target.id)?;
    state
        .db
        .update_session_working_dir(&session.id, Some(&target.path))?;
    let source_id = session.workspace_id.take();
    session.workspace_id = Some(target.id.clone());
    session.working_dir = Some(target.path);
    let _ = state
        .event_bus
        .publish(mahcode_core::SystemEvent::SessionMetadataChanged {
            session_id: session.id,
            pinned_at: session.pinned_at,
            archived_at: session.archived_at,
            workspace_id: Some(target.id.clone()),
        });
    crate::workspace_events::publish_workspace_updated_by_id(state, &target.id);
    if let Some(source) = source_id.as_deref() {
        crate::workspace_events::publish_workspace_updated_by_id(state, source);
    }
    Ok(())
}
