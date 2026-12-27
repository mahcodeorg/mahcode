//! Launching sessions into workspaces on behalf of other sessions: the
//! `workspace` option of MCP `create_session` and of background `subagent`.
//!
//! A `new` workspace is a managed worktree created through the regular
//! lifecycle in [`crate::workspace_create`], recorded with lineage
//! (`parent_workspace_id` = the caller's workspace, `created_by_session_id` =
//! the caller session).

use std::path::{Path, PathBuf};
use std::collections::HashSet;

use mahcode_agent::{
    ChildWorkspace, ChildWorkspaceProvisioner, ChildWorkspaceRequest, ChildWorkspaceTarget,
};
use mahcode_core::tool::BoxFuture;
use mahcode_core::SessionId;

use crate::AppState;
use crate::ProjectRecord;
use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceRecord, WorkspaceSetupState};
use crate::workspace_create::{
    WorkspaceLifecycleError, create_managed_worktree, generate_workspace_name,
    managed_worktree_path, resolve_base_ref,
};
use crate::workspace_discovery::unique_slug;

/// Inputs for [`create_child_workspace`].
pub(crate) struct ChildWorkspaceSpec<'a> {
    pub project: &'a ProjectRecord,
    pub parent_workspace_id: Option<&'a str>,
    pub created_by_session_id: Option<&'a SessionId>,
    /// Requested session title; the workspace name is derived from it.
    pub title: Option<&'a str>,
}

/// Lowercase `[a-z0-9-]` slug of `title`, at most 40 chars; `None` when empty.
pub(crate) fn slugify_title(title: &str) -> Option<String> {
    let mut slug = String::new();
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed: String = slug.trim_matches('-').chars().take(40).collect();
    let trimmed = trimmed.trim_end_matches('-').to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Create a managed workspace for a session-requested `new` workspace and
/// publish `WorkspaceCreated`.
pub(crate) async fn create_child_workspace(
    state: &AppState,
    data_dir: &Path,
    spec: ChildWorkspaceSpec<'_>,
) -> Result<WorkspaceRecord, String> {
    let project = spec.project;
    let _ = state.db.ensure_primary_workspace(&project.id);
    let taken: Vec<String> = state
        .db
        .list_workspaces(&project.id, true, true)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|w| w.name)
        .collect();
    let taken_set: HashSet<String> = taken.iter().cloned().collect();
    let display_name = spec
        .title
        .and_then(crate::workspace_names::foreign_display_name);
    let name = match spec.title {
        Some(title) if display_name.is_some() => crate::workspace_names::safe_name(title, &taken),
        title => match title.and_then(slugify_title) {
            Some(base) => unique_slug(&taken_set, &base),
            None => generate_workspace_name(&taken),
        },
    };
    let project_path = PathBuf::from(&project.path);
    let base_ref = resolve_base_ref(&project_path, None, None)
        .await
        .map_err(|e| e.message())?;
    let wt_path = managed_worktree_path(data_dir, &project.id, &name);

    // A branch left over from a deleted workspace must not block creation.
    let mut branch = format!("mahcode/{name}");
    let mut attempt = 2;
    loop {
        match create_managed_worktree(&project_path, &wt_path, &branch, &base_ref, false).await {
            Ok(()) => break,
            Err(WorkspaceLifecycleError::BranchExists(_)) if attempt <= 6 => {
                branch = format!("mahcode/{name}-{attempt}");
                attempt += 1;
            }
            Err(err) => return Err(err.message()),
        }
    }

    // A parent from another project is dropped rather than linked cross-project.
    let parent_workspace_id = spec.parent_workspace_id.filter(|id| {
        state
            .db
            .get_workspace(id)
            .ok()
            .flatten()
            .is_some_and(|p| p.project_id == project.id)
    });
    let created_by = spec.created_by_session_id.map(ToString::to_string);
    let wt_str = wt_path.to_string_lossy().to_string();
    let record = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project.id,
            path: &wt_str,
            kind: WorkspaceKind::Managed,
            name: &name,
            display_name: display_name.as_deref(),
            base_ref: Some(&base_ref),
            parent_workspace_id,
            created_by_session_id: created_by.as_deref(),
            note: "",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .map_err(|e| e.to_string())?;
    let _ = state.db.set_workspace_owned_branch(&record.id, &branch);
    crate::workspace_events::publish_workspace_created(state, &record);
    Ok(record)
}

/// Look up `workspace_id` and require it to belong to `project_id`.
pub(crate) fn resolve_existing_workspace(
    state: &AppState,
    project_id: &str,
    workspace_id: &str,
) -> Result<WorkspaceRecord, String> {
    match state.db.get_workspace(workspace_id) {
        Ok(Some(ws)) if ws.project_id == project_id => Ok(ws),
        Ok(Some(_)) => Err(format!(
            "workspace {workspace_id} belongs to a different project"
        )),
        Ok(None) => Err(format!("workspace not found: {workspace_id}")),
        Err(e) => Err(format!("database error: {e}")),
    }
}

/// The workspace a session currently lives in.
pub(crate) fn session_workspace_id(state: &AppState, session_id: &SessionId) -> Option<String> {
    state
        .db
        .lock()
        .query_row(
            "SELECT workspace_id FROM sessions WHERE id = ?1",
            rusqlite::params![session_id.0],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
}

/// Put an already persisted session into `ws` (workspace + working directory).
pub(crate) fn place_session(
    state: &AppState,
    session_id: &SessionId,
    ws: &WorkspaceRecord,
) -> Result<(), String> {
    state
        .db
        .update_session_working_dir(session_id, Some(&ws.path))
        .map_err(|e| e.to_string())?;
    state
        .db
        .assign_session_to_workspace(session_id, &ws.id)
        .map_err(|e| e.to_string())?;
    let _ = state.db.lock().execute(
        "UPDATE workspaces SET last_activity_at = ?1 WHERE id = ?2",
        rusqlite::params![
            chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            ws.id
        ],
    );
    Ok(())
}

/// Server side of the background `subagent` `workspace` option.
pub(crate) struct ServerChildWorkspaces {
    pub state: AppState,
    pub data_dir: PathBuf,
}

impl ChildWorkspaceProvisioner for ServerChildWorkspaces {
    fn provision(
        &self,
        request: ChildWorkspaceRequest,
    ) -> BoxFuture<'_, Result<ChildWorkspace, String>> {
        Box::pin(async move {
            let parent = self
                .state
                .db
                .get_session(&request.parent_session_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "parent session not found".to_string())?;
            let project = self
                .state
                .db
                .get_project_by_id(&parent.project_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "project not found".to_string())?;
            let ws = match request.target {
                ChildWorkspaceTarget::New => {
                    let parent_ws = session_workspace_id(&self.state, &request.parent_session_id);
                    create_child_workspace(
                        &self.state,
                        &self.data_dir,
                        ChildWorkspaceSpec {
                            project: &project,
                            parent_workspace_id: parent_ws.as_deref(),
                            created_by_session_id: Some(&request.parent_session_id),
                            title: Some(&request.display_name),
                        },
                    )
                    .await?
                }
                ChildWorkspaceTarget::Existing(id) => {
                    resolve_existing_workspace(&self.state, &project.id, &id)?
                }
            };
            Ok(ChildWorkspace {
                workspace_id: ws.id,
                path: PathBuf::from(ws.path),
            })
        })
    }

    fn place_child(&self, child_session_id: SessionId, workspace: &ChildWorkspace) -> Result<(), String> {
        let ws = self
            .state
            .db
            .get_workspace(&workspace.workspace_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "workspace not found".to_string())?;
        place_session(&self.state, &child_session_id, &ws)
    }
}

/// Resolve a non-`current` `workspace` request for `create_session`.
pub(crate) async fn resolve_requested_workspace(
    state: &AppState,
    data_dir: &Path,
    target: ChildWorkspaceTarget,
    project: &ProjectRecord,
    owner_session_id: Option<&SessionId>,
    title: Option<&str>,
) -> Result<WorkspaceRecord, String> {
    match target {
        ChildWorkspaceTarget::Existing(id) => resolve_existing_workspace(state, &project.id, &id),
        ChildWorkspaceTarget::New => {
            let parent_ws = owner_session_id.and_then(|id| session_workspace_id(state, id));
            create_child_workspace(
                state,
                data_dir,
                ChildWorkspaceSpec {
                    project,
                    parent_workspace_id: parent_ws.as_deref(),
                    created_by_session_id: owner_session_id,
                    title,
                },
            )
            .await
        }
    }
}

/// Provisioner wired into the `subagent` / `spawn_agent` tools.
pub(crate) fn provisioner(state: &AppState) -> std::sync::Arc<dyn ChildWorkspaceProvisioner> {
    std::sync::Arc::new(ServerChildWorkspaces {
        state: state.clone(),
        data_dir: crate::daemon::default_data_dir(),
    })
}
