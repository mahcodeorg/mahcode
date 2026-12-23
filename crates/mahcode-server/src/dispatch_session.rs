//! Lazy session bootstrap for a turn that references an unknown session.

use chrono::Utc;
use mahcode_core::{Session, SessionId, SessionStatus, SystemEvent};
use uuid::Uuid;

use crate::AppState;
use crate::db::{Database, ProjectRecord, SessionRecord};
use crate::error::ServerError;

/// Returns the id of a default project to attach lazily-created sessions to.
///
/// Prefers the most recent existing project; when none exist, creates one for
/// the current working directory so a session can always be persisted.
fn default_project_id(db: &Database) -> Result<String, ServerError> {
    let projects = db.list_projects()?;
    if let Some(project) = projects.into_iter().last() {
        return Ok(project.id);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let name = cwd
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mahcode-project")
        .to_string();
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: cwd.to_string_lossy().to_string(),
        name,
        created_at: Utc::now(),
    };
    db.insert_project(&project)?;
    Ok(project.id)
}

/// Provisional title for a lazily created session derived from prompt content.
fn provisional_title(user_content: &str) -> String {
    crate::session_titler::smart_provisional_title(user_content)
}

/// Load `session_id`, creating it (and a default project if the store is
/// empty) on first reference. Returns the session record and whether it was
/// just created lazily. The provisional title is derived from `user_content`.
pub(crate) fn load_or_create_session(
    state: &AppState,
    session_id: SessionId,
    user_content: &str,
) -> Result<(SessionRecord, bool), ServerError> {
    match state.db.get_session(&session_id) {
        Ok(Some(record)) => Ok((record, false)),
        Ok(None) => {
            let project_id = default_project_id(&state.db)?;
            let now = Utc::now();
            let title = provisional_title(user_content);
            let session = Session {
                id: session_id,
                project_id: project_id.clone(),
                parent_session_id: None,
                agent: "Code".to_string(),
                title: Some(title.clone()),
                status: SessionStatus::Running,
                messages: Vec::new(),
                created_at: now,
                updated_at: now,
            };
            state.db.insert_session(&session)?;
            let _ = state
                .event_bus
                .publish(SystemEvent::SessionCreated { session_id });
            let record = state
                .db
                .get_session(&session_id)?
                .expect("newly inserted session must be readable");
            Ok((record, true))
        }
        Err(error) => Err(error),
    }
}
