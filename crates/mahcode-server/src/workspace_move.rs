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
    session.workspace_id = Some(target.id);
    session.working_dir = Some(target.path);
    Ok(())
}
