//! Project-scoped session selection and creation for CLI handlers.

use mahcode_core::SessionId;
use mahcode_server::{ProjectRecord, SessionRecord};
use serde_json::json;

use crate::error::CliError;

use super::{get_json, post_json};

/// Resume the most recent session on the daemon, or create one for this project.
///
/// With no existing sessions, the project is registered for the current
/// working directory (if needed) and an interactive session is attached to it.
pub(super) async fn resolve_or_create_session(base_url: &str) -> Result<SessionId, CliError> {
    let client = reqwest::Client::new();
    let project = resolve_or_create_project(&client, base_url).await?;

    let sessions: Vec<SessionRecord> =
        get_json(&client, &format!("{base_url}/api/sessions")).await?;
    if let Some(session) = sessions
        .into_iter()
        .rev()
        .find(|session| session.project_id == project.id)
    {
        return Ok(session.id);
    }

    let session: SessionRecord = post_json(
        &client,
        &format!("{base_url}/api/sessions"),
        &json!({
            "project_id": project.id,
            "agent": "Code",
            "title": "Interactive Session",
        }),
    )
    .await?;
    Ok(session.id)
}

/// Create a one-shot `run` session attached to the directory where Mahcode
/// was invoked. This avoids the daemon-global fallback project.
pub(super) async fn create_session_for_current_project(
    base_url: &str,
    prompt: &str,
) -> Result<SessionId, CliError> {
    let client = reqwest::Client::new();
    let project = resolve_or_create_project(&client, base_url).await?;
    let title = prompt
        .chars()
        .take(50)
        .collect::<String>()
        .trim()
        .to_string();
    let session: SessionRecord = post_json(
        &client,
        &format!("{base_url}/api/sessions"),
        &json!({
            "project_id": project.id,
            "agent": "Code",
            "title": title,
        }),
    )
    .await?;
    Ok(session.id)
}

/// Find or register the project for the process working directory.
///
/// Project identity is path-based. Canonicalizing both sides avoids creating
/// duplicate projects when the same directory is entered through a symlink.
async fn resolve_or_create_project(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<ProjectRecord, CliError> {
    let cwd = std::env::current_dir()
        .map_err(|error| CliError::Daemon(format!("failed to read current directory: {error}")))?;
    let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
    let projects: Vec<ProjectRecord> =
        get_json(client, &format!("{base_url}/api/projects")).await?;
    if let Some(project) = projects.into_iter().find(|project| {
        let path = std::path::PathBuf::from(&project.path);
        std::fs::canonicalize(&path).unwrap_or(path) == cwd
    }) {
        return Ok(project);
    }

    let name = cwd
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mahcode-project")
        .to_string();
    post_json(
        client,
        &format!("{base_url}/api/projects"),
        &json!({ "path": cwd, "name": name }),
    )
    .await
}
