use std::path::Path;

use chrono::Utc;
use uuid::Uuid;

use crate::{AppState, ProjectRecord, ServerError};

pub(super) fn resolve_requested_model(
    state: &AppState,
    requested: Option<&str>,
) -> Result<String, ServerError> {
    let chosen = requested
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
        .or_else(|| latest_selected_model(state));
    let model = chosen.ok_or_else(|| {
        ServerError::BadRequest(
            "no model is selected or configured; choose a model before starting a session".into(),
        )
    })?;
    crate::dispatch_external::check_external_model_available(&model)?;
    if !state.model_is_available(&model) {
        return Err(ServerError::BadRequest(format!(
            "model '{model}' is not configured or available"
        )));
    }
    Ok(model)
}

fn latest_selected_model(state: &AppState) -> Option<String> {
    let latest = state
        .db
        .list_sessions(None)
        .ok()?
        .into_iter()
        .filter(|session| {
            session.parent_session_id.is_none()
                && session.selected_model.is_some()
                && session.model_selected_at.is_some()
        })
        .max_by_key(|session| session.model_selected_at)
        .and_then(|session| session.selected_model);
    latest.or_else(|| state.default_model.clone())
}

pub(super) fn resolve_directory(directory: Option<&str>) -> Result<String, ServerError> {
    let provided = directory
        .map(crate::project_path::unquote)
        .filter(|path| !path.is_empty());
    let path = provided
        .map(std::path::PathBuf::from)
        .or_else(std::env::home_dir)
        .ok_or_else(|| ServerError::BadRequest("could not resolve the home directory".into()))?;
    let canonical = path.canonicalize().map_err(|error| {
        ServerError::BadRequest(format!(
            "directory is unavailable '{}': {error}",
            path.display()
        ))
    })?;
    if !canonical.is_dir() {
        return Err(ServerError::BadRequest(format!(
            "directory is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical.to_string_lossy().into_owned())
}

pub(super) fn get_or_create_project(
    state: &AppState,
    directory: &str,
) -> Result<ProjectRecord, ServerError> {
    if let Some(project) = state.db.find_project_by_directory(directory)? {
        return Ok(project);
    }
    let path = Path::new(directory);
    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: directory.to_string(),
        name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(directory)
            .to_string(),
        created_at: Utc::now(),
    };
    match state.db.insert_project(&project) {
        Ok(()) => Ok(project),
        Err(ServerError::DuplicatePath(_)) => state
            .db
            .find_project_by_directory(directory)?
            .ok_or_else(|| ServerError::BadRequest("project creation raced and vanished".into())),
        Err(error) => Err(error),
    }
}
