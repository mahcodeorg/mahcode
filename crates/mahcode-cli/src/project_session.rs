//! Project-scoped session selection and creation for CLI handlers.

use std::path::{Path, PathBuf};

use mahcode_core::SessionId;
use mahcode_server::{ProjectRecord, SessionRecord};
use serde_json::json;

use crate::error::CliError;

use super::{get_json, post_json};

/// Resume the most recent session on the daemon, or create one for this project.
///
/// Find or resume a session for a given project directory, or create a new
/// interactive session if none exists.
///
/// With no existing sessions, the project is registered for the specified
/// directory (or current working directory / remote default) and an
/// interactive session is attached to it.
pub(super) async fn resolve_or_create_session(
    base_url: &str,
    client: &reqwest::Client,
    project_dir: Option<&Path>,
) -> Result<SessionId, CliError> {
    let project = match project_dir {
        Some(dir) => resolve_or_create_project_for_dir(client, base_url, dir).await?,
        None => resolve_or_create_project(client, base_url).await?,
    };

    let sessions: Vec<SessionRecord> =
        get_json(client, &format!("{base_url}/api/sessions")).await?;
    let saved = read_last_viewed(
        &mahcode_server::default_data_dir(),
        Path::new(&project.path),
    );
    if let Some(session) = select_session(&sessions, &project.id, saved) {
        return Ok(session);
    }

    let session: SessionRecord = post_json(
        client,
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

/// Create a session attached to a specific project directory (or the current working directory).
pub(super) async fn create_session_for_project_dir(
    base_url: &str,
    prompt: &str,
    project_dir: Option<&Path>,
) -> Result<SessionId, CliError> {
    let client = reqwest::Client::new();
    create_session_for_project_dir_with_client(&client, base_url, prompt, project_dir).await
}

/// Create a session attached to a specific project directory using a preconfigured HTTP client.
pub(super) async fn create_session_for_project_dir_with_client(
    client: &reqwest::Client,
    base_url: &str,
    prompt: &str,
    project_dir: Option<&Path>,
) -> Result<SessionId, CliError> {
    let project = match project_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => resolve_or_create_project_for_dir(client, base_url, dir).await?,
        None => {
            let cwd = std::env::current_dir().map_err(|error| {
                CliError::Daemon(format!("failed to read current directory: {error}"))
            })?;
            resolve_or_create_project_for_dir(client, base_url, &cwd).await?
        }
    };
    let title = prompt
        .chars()
        .take(50)
        .collect::<String>()
        .trim()
        .to_string();
    let session: SessionRecord = post_json(
        client,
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

/// Create a one-shot `run` session attached to the directory where Mahcode
/// was invoked. This avoids the daemon-global fallback project.
pub(super) async fn create_session_for_current_project(
    base_url: &str,
    prompt: &str,
) -> Result<SessionId, CliError> {
    create_session_for_project_dir(base_url, prompt, None).await
}

/// Find or register the project for a specific directory.
///
/// Project identity is path-based. Canonicalizing both sides avoids creating
/// duplicate projects when the same directory is entered through a symlink.
pub(super) async fn resolve_or_create_project_for_dir(
    client: &reqwest::Client,
    base_url: &str,
    dir: &Path,
) -> Result<ProjectRecord, CliError> {
    let target = if dir.exists() {
        mahcode_core::platform::strip_verbatim_prefix(
            std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()),
        )
    } else {
        dir.to_path_buf()
    };
    let projects: Vec<ProjectRecord> =
        get_json(client, &format!("{base_url}/api/projects")).await?;
    if let Some(project) = projects.into_iter().find(|project| {
        let project_path = Path::new(&project.path);
        project_path == dir
            || project_path == target
            || canonical_project(project_path) == target
    }) {
        return Ok(project);
    }

    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("mahcode-project")
        .to_string();
    post_json(
        client,
        &format!("{base_url}/api/projects"),
        &json!({ "path": target, "name": name }),
    )
    .await
}

async fn resolve_or_create_project(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<ProjectRecord, CliError> {
    let cwd = std::env::current_dir()
        .map_err(|error| CliError::Daemon(format!("failed to read current directory: {error}")))?;
    resolve_or_create_project_for_dir(client, base_url, &cwd).await
}

/// Select only parent sessions belonging to this project. A stale saved value
/// must never cause a different project or a child session to be opened.
fn select_session(
    sessions: &[SessionRecord],
    project_id: &str,
    saved: Option<SessionId>,
) -> Option<SessionId> {
    let parents = || {
        sessions
            .iter()
            .filter(|s| {
                s.project_id == project_id
                    && s.parent_session_id.is_none()
                    && s.owner_session_id.is_none()
            })
    };
    saved
        .filter(|id| parents().any(|s| s.id == *id))
        .or_else(|| {
            parents()
                .max_by_key(|s| (s.updated_at, s.created_at))
                .map(|s| s.id)
        })
}

fn canonical_project(path: &Path) -> PathBuf {
    mahcode_core::platform::strip_verbatim_prefix(
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
    )
}

// A stable hash keeps filenames short, while the saved path detects collisions.
fn viewed_file(dir: &Path, project: &Path) -> PathBuf {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in project.to_string_lossy().as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    dir.join("last-viewed").join(format!("{hash:016x}.json"))
}

fn read_last_viewed(dir: &Path, project: &Path) -> Option<SessionId> {
    let project = canonical_project(project);
    let data = std::fs::read(viewed_file(dir, &project)).ok()?;
    let (saved_project, id): (PathBuf, SessionId) = serde_json::from_slice(&data).ok()?;
    (saved_project == project).then_some(id)
}

pub(super) fn remember_viewed(project: &str, id: SessionId) {
    if project.trim().is_empty() {
        return;
    }
    if let Err(error) =
        write_last_viewed(&mahcode_server::default_data_dir(), Path::new(project), id)
    {
        tracing::warn!(%error, "could not save last viewed session");
    }
}

fn write_last_viewed(dir: &Path, project: &Path, id: SessionId) -> std::io::Result<()> {
    let project = canonical_project(project);
    let path = viewed_file(dir, &project);
    std::fs::create_dir_all(path.parent().expect("last-viewed has a parent"))?;
    let temp = path.with_extension(format!("{}.tmp", SessionId::new()));
    let bytes = serde_json::to_vec(&(project, id))?;
    std::fs::write(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, &path) {
        let _ = std::fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

pub(super) fn parse_remote_endpoints(addr: &str) -> (String, String) {
    let addr = addr.trim().trim_end_matches('/');
    let (host_port, scheme) = if let Some(stripped) = addr.strip_prefix("http://") {
        (stripped, "http")
    } else if let Some(stripped) = addr.strip_prefix("https://") {
        (stripped, "https")
    } else if let Some(stripped) = addr.strip_prefix("ws://") {
        (stripped, "http")
    } else if let Some(stripped) = addr.strip_prefix("wss://") {
        (stripped, "https")
    } else {
        (addr, "http")
    };
    let ws_scheme = if scheme == "https" { "wss" } else { "ws" };
    (
        format!("{scheme}://{host_port}"),
        format!("{ws_scheme}://{host_port}/api/ws"),
    )
}

#[cfg(test)]
#[path = "project_session_tests.rs"]
mod tests;
