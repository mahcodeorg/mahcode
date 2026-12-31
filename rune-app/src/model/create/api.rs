//! The requests behind the three "new" flows, with the web app's paths and bodies.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{DEFAULT_AGENT, PLACEHOLDER_TITLE, Target};
use crate::model::overview::types::Session;
use crate::model::permissions::PermissionMode;
use crate::model::settings::api::{call_json, encode, read_only};
use crate::model::settings::types::Refusal;
use crate::model::sidebar::types::{Project, Workspace};
use crate::model::source::Source;

/// How long one of these requests may take.
const TIMEOUT: u64 = 60;

/// Why a session is not ready for its first message. `created` is the session that exists all the
/// same, so that another try uses it instead of making a second one.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionFailure {
    pub created: Option<String>,
    pub message: String,
}

#[derive(Deserialize)]
struct CreatedId {
    session_id: String,
}

fn send<T: serde::de::DeserializeOwned>(
    source: &Source,
    method: &str,
    path: &str,
    body: Option<&Value>,
    what: &str,
) -> Result<T, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    call_json(client, method, path, body, TIMEOUT, what)
}

/// Creates the session of a draft and gives it `model` and `permission_mode`
/// (`createDraftSession`). `existing` is a session an earlier try made.
pub fn create_session(
    source: &Source,
    target: &Target,
    model: Option<&str>,
    permission_mode: Option<PermissionMode>,
    existing: Option<&str>,
) -> Result<Session, SessionFailure> {
    let fail = |created: Option<&str>, refusal: Refusal| SessionFailure {
        // A session that is gone is made again.
        created: created.filter(|_| refusal.status != 404).map(str::to_owned),
        message: refusal.message,
    };
    let read = |id: &str| -> Result<Session, SessionFailure> {
        let path = format!("/api/sessions/{}", encode(id));
        send(source, "GET", &path, None, "session").map_err(|e| fail(Some(id), e))
    };
    let record = if let Some(id) = existing {
        read(id)?
    } else if let Some(workspace) = &target.workspace_id {
        let path = format!("/api/workspaces/{}/sessions", encode(workspace));
        let body = model.map_or_else(|| json!({}), |m| json!({ "model": m }));
        let made: CreatedId =
            send(source, "POST", &path, Some(&body), "new session").map_err(|e| fail(None, e))?;
        read(&made.session_id)?
    } else if let Some(project) = &target.project_id {
        let body = json!({
            "project_id": project,
            "agent": DEFAULT_AGENT,
            "title": PLACEHOLDER_TITLE,
        });
        send(source, "POST", "/api/sessions", Some(&body), "new session")
            .map_err(|e| fail(None, e))?
    } else {
        return Err(SessionFailure {
            created: None,
            message: "Draft has no project or workspace".to_owned(),
        });
    };
    let record = match model {
        Some(model) if record.selected_model.as_deref() != Some(model) => {
            let path = format!("/api/sessions/{}", encode(&record.id));
            let body = json!({ "selected_model": model });
            send(source, "PATCH", &path, Some(&body), "session")
                .map_err(|e| fail(Some(&record.id), e))?
        }
        _ => record,
    };
    // Without the chosen mode the session would run with the default, usually full access, so a
    // refusal stops the first message. An earlier try may have saved another choice, even when its
    // answer was lost: then "Default" is sent as well.
    if permission_mode.is_some() || existing.is_some() {
        let path = format!("/api/sessions/{}", encode(&record.id));
        let body = json!({ "permission_mode": permission_mode });
        send::<Value>(source, "PATCH", &path, Some(&body), "session").map_err(|mut e| {
            let mode = permission_mode.map_or("Default", PermissionMode::label);
            // Codex has no "Ask for approval"; a draft keeps it if it was picked for another model.
            let why = if e.message.contains("unsupported_permission_mode") {
                "this model does not support it. Pick another mode or model."
            } else {
                &e.message
            };
            e.message = format!("permission mode \"{mode}\" was not set: {why}");
            fail(Some(&record.id), e)
        })?;
    }
    Ok(record)
}

/// `CreateWorkspaceRequest`; empty fields are not sent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkspaceFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CreatedWorkspace {
    pub workspace: Workspace,
    pub session_id: Option<String>,
}

/// The words of `useShellActions.describe`.
fn describe(refusal: Refusal) -> String {
    match refusal.code.as_deref() {
        Some("git_not_installed") => {
            "Git is not installed on this machine. Install Git to create isolated worktrees."
                .to_owned()
        }
        Some("not_git" | "not_a_git_repo") => "This folder is not a Git repository.".to_owned(),
        _ => refusal.message,
    }
}

pub fn create_workspace(
    source: &Source,
    project_id: &str,
    fields: &WorkspaceFields,
) -> Result<CreatedWorkspace, String> {
    let path = format!("/api/projects/{}/workspaces", encode(project_id));
    let body = serde_json::to_value(fields).map_err(|e| e.to_string())?;
    send(source, "POST", &path, Some(&body), "new workspace").map_err(describe)
}

pub fn create_project(source: &Source, path: &str, name: &str) -> Result<Project, String> {
    let body = json!({ "path": path, "name": name });
    send(source, "POST", "/api/projects", Some(&body), "new project").map_err(|e| e.message)
}
