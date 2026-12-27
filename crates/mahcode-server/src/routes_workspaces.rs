//! HTTP routes for workspace CRUD and session creation inside a workspace (§4.1).

use std::path::PathBuf;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::db_workspaces::{
    NewWorkspace, WorkspaceKind, WorkspacePatch, WorkspaceRecord, WorkspaceSetupState,
};
use crate::git_runner::workspace_git_summary;
use crate::workspace_create::{
    WorkspaceLifecycleError, create_managed_worktree, generate_workspace_name,
    managed_worktree_path, resolve_base_ref, validate_branch_name, validate_workspace_name,
};
use crate::workspace_remove::remove_managed_worktree;

#[derive(Debug, Default, Deserialize)]
pub struct ListWorkspacesQuery {
    #[serde(default)]
    pub include_external: bool,
    #[serde(default)]
    pub include_archived: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreateWorkspaceRequest {
    pub name: Option<String>,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    #[serde(default)]
    pub existing_branch: bool,
    #[serde(default)]
    pub note: String,
    pub parent_workspace_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateWorkspaceRequest {
    #[serde(default)]
    pub display_name: Option<Option<String>>,
    pub note: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<Option<i64>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteWorkspaceQuery {
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub delete_sessions: bool,
}

/// Title a new workspace session carries until its first message names it
/// (`session_titler::is_placeholder_title` recognises it).
pub const PLACEHOLDER_SESSION_TITLE: &str = "Interactive Session";

#[derive(Debug, Default, Deserialize)]
pub struct CreateWorkspaceSessionRequest {
    pub model: Option<String>,
}

fn err_resp(status: StatusCode, code: &str, message: Option<String>) -> Response {
    let body = match message {
        Some(msg) => json!({ "error": code, "code": code, "message": msg }),
        None => json!({ "error": code, "code": code }),
    };
    (status, Json(body)).into_response()
}

pub(crate) fn lifecycle_err_status(err: &WorkspaceLifecycleError) -> (StatusCode, &'static str, String) {
    let (status, code) = match err {
        WorkspaceLifecycleError::InvalidName(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_name"),
        WorkspaceLifecycleError::InvalidBranch(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_branch"),
        WorkspaceLifecycleError::InvalidPath(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_path"),
        WorkspaceLifecycleError::NotGit => (StatusCode::PRECONDITION_FAILED, "not_git"),
        WorkspaceLifecycleError::GitNotInstalled => (StatusCode::PRECONDITION_FAILED, "git_not_installed"),
        WorkspaceLifecycleError::NotManaged => (StatusCode::UNPROCESSABLE_ENTITY, "not_managed"),
        WorkspaceLifecycleError::BranchExists(_) => (StatusCode::CONFLICT, "branch_exists"),
        WorkspaceLifecycleError::Dirty(_) => (StatusCode::CONFLICT, "workspace_dirty"),
        WorkspaceLifecycleError::InUse(_) => (StatusCode::CONFLICT, "workspace_in_use"),
        WorkspaceLifecycleError::Git(_) | WorkspaceLifecycleError::Io(_) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "git_failed")
        }
    };
    (status, code, err.message())
}

fn data_dir() -> PathBuf {
    crate::daemon::default_data_dir()
}

async fn attach_git_summary(mut ws: WorkspaceRecord) -> WorkspaceRecord {
    let path = PathBuf::from(&ws.path);
    if let Ok(summary) = workspace_git_summary(&path).await {
        ws.git = Some(crate::db_workspaces::WorkspaceGitSummary {
            branch: summary.branch,
            ahead: summary.ahead,
            behind: summary.behind,
            dirty_files: u32::try_from(summary.dirty_files).unwrap_or(u32::MAX),
            insertions: u32::try_from(summary.insertions).unwrap_or(u32::MAX),
            deletions: u32::try_from(summary.deletions).unwrap_or(u32::MAX),
        });
    }
    ws
}

pub async fn list_workspaces(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(query): Query<ListWorkspacesQuery>,
) -> Response {
    let project = match state.db.get_project_by_id(&project_id).ok().flatten() {
        Some(p) => p,
        None => return err_resp(StatusCode::NOT_FOUND, "project_not_found", None),
    };
    let _ = state.db.ensure_primary_workspace(&project_id);
    if query.include_external {
        if let Ok(found) = crate::workspace_discovery::reconcile_external_worktrees_cached(
            &state.db,
            &project_id,
            std::path::Path::new(&project.path),
        )
        .await
        {
            for record in &found.added {
                crate::workspace_events::publish_workspace_created(&state, record);
            }
        }
    }
    let rows = match state
        .db
        .list_workspaces(&project_id, query.include_external, query.include_archived)
    {
        Ok(rows) => rows,
        Err(err) => {
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(attach_git_summary(row).await);
    }
    (StatusCode::OK, Json(out)).into_response()
}

pub async fn get_workspace(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Response {
    match state.db.get_workspace(&workspace_id) {
        Ok(Some(ws)) => (StatusCode::OK, Json(attach_git_summary(ws).await)).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "workspace_not_found", None),
        Err(err) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        ),
    }
}

pub(crate) async fn create_workspace_core(
    state: &AppState,
    project_id: &str,
    req: CreateWorkspaceRequest,
) -> Result<WorkspaceRecord, (StatusCode, &'static str, Option<String>)> {
    let project = match state.db.get_project_by_id(project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Err((StatusCode::NOT_FOUND, "project_not_found", None)),
        Err(err) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            ));
        }
    };

    let existing_names: Vec<String> = state
        .db
        .list_workspaces(project_id, true, true)
        .unwrap_or_default()
        .into_iter()
        .map(|w| w.name)
        .collect();

    // A name in another alphabet is shown as typed; its folder and branch get
    // a plain one.
    let display_name = req
        .name
        .as_deref()
        .and_then(crate::workspace_names::foreign_display_name);
    let name = match req.name.as_deref() {
        Some(raw) if display_name.is_some() => {
            crate::workspace_names::safe_name(raw, &existing_names)
        }
        Some(raw) => match validate_workspace_name(raw) {
            Ok(valid) => valid.to_string(),
            Err(err) => {
                let (s, c, m) = lifecycle_err_status(&err);
                return Err((s, c, Some(m)));
            }
        },
        None => generate_workspace_name(&existing_names),
    };
    if existing_names.iter().any(|n| n == &name) {
        return Err((StatusCode::CONFLICT, "workspace_name_taken", Some(name)));
    }

    if let Some(parent_id) = req.parent_workspace_id.as_deref() {
        match state.db.get_workspace(parent_id) {
            Ok(Some(parent)) if parent.project_id == project_id => {}
            Ok(Some(_)) => {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_parent_workspace",
                    Some("parent workspace belongs to a different project".to_string()),
                ));
            }
            Ok(None) => {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_parent_workspace",
                    Some(format!("parent workspace not found: {parent_id}")),
                ));
            }
            Err(err) => {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    Some(err.to_string()),
                ));
            }
        }
    }

    let branch = req.branch.unwrap_or_else(|| format!("mahcode/{name}"));
    if let Err(err) = validate_branch_name(&branch) {
        let (s, c, m) = lifecycle_err_status(&err);
        return Err((s, c, Some(m)));
    }

    let project_path = PathBuf::from(&project.path);
    let base_ref = match resolve_base_ref(&project_path, req.base_ref.as_deref(), None).await {
        Ok(base) => base,
        Err(err) => {
            let (s, c, m) = lifecycle_err_status(&err);
            return Err((s, c, Some(m)));
        }
    };

    let wt_path = managed_worktree_path(&data_dir(), project_id, &name);
    if let Err(err) = create_managed_worktree(
        &project_path,
        &wt_path,
        &branch,
        &base_ref,
        req.existing_branch,
    )
    .await
    {
        let (s, c, m) = lifecycle_err_status(&err);
        return Err((s, c, Some(m)));
    }

    let wt_str = wt_path.to_string_lossy().to_string();
    let created = match state.db.insert_workspace(&NewWorkspace {
        project_id,
        path: &wt_str,
        kind: WorkspaceKind::Managed,
        name: &name,
        display_name: display_name.as_deref(),
        base_ref: Some(&base_ref),
        parent_workspace_id: req.parent_workspace_id.as_deref(),
        created_by_session_id: None,
        note: &req.note,
        setup_state: WorkspaceSetupState::Ok,
        sort_order: None,
    }) {
        Ok(ws) => ws,
        Err(err) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            ));
        }
    };

    if !req.existing_branch {
        let _ = state.db.set_workspace_owned_branch(&created.id, &branch);
    }
    let workspace = attach_git_summary(created).await;
    crate::workspace_events::publish_workspace_created(state, &workspace);
    Ok(workspace)
}

pub async fn create_workspace(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Json(req): Json<CreateWorkspaceRequest>,
) -> Response {
    match create_workspace_core(&state, &project_id, req).await {
        Ok(workspace) => (StatusCode::ACCEPTED, Json(json!({ "workspace": workspace }))).into_response(),
        Err((status, code, msg)) => err_resp(status, code, msg),
    }
}

pub async fn update_workspace(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<UpdateWorkspaceRequest>,
) -> Response {
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let pinned_at = req
        .pinned
        .map(|flag| if flag { Some(now.as_str()) } else { None });
    let archived_at = req
        .archived
        .map(|flag| if flag { Some(now.as_str()) } else { None });

    let patch = WorkspacePatch {
        display_name: req.display_name.as_ref().map(|o| o.as_deref()),
        note: req.note.as_deref(),
        pinned_at,
        archived_at,
        sort_order: req.sort_order,
        setup_state: None,
        last_activity_at: None,
    };

    match state.db.update_workspace(&workspace_id, &patch) {
        Ok(Some(ws)) => {
            let ws = attach_git_summary(ws).await;
            crate::workspace_events::publish_workspace_updated(&state, &ws);
            (StatusCode::OK, Json(ws)).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "workspace_not_found", None),
        Err(err) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        ),
    }
}

pub(crate) async fn delete_workspace_core(
    state: &AppState,
    workspace_id: &str,
    force: bool,
    delete_sessions: bool,
) -> Result<(), (StatusCode, &'static str, Option<String>)> {
    delete_workspace_core_in(state, &data_dir(), workspace_id, force, delete_sessions).await
}

pub(crate) async fn delete_workspace_core_in(
    state: &AppState,
    data_dir: &std::path::Path,
    workspace_id: &str,
    force: bool,
    delete_sessions: bool,
) -> Result<(), (StatusCode, &'static str, Option<String>)> {
    let ws = match state.db.get_workspace(workspace_id) {
        Ok(Some(ws)) => ws,
        Ok(None) => return Err((StatusCode::NOT_FOUND, "workspace_not_found", None)),
        Err(err) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            ));
        }
    };
    if ws.kind != WorkspaceKind::Managed {
        let (s, c, m) = lifecycle_err_status(&WorkspaceLifecycleError::NotManaged);
        return Err((s, c, Some(m)));
    }

    let project = match state.db.get_project_by_id(&ws.project_id) {
        Ok(Some(p)) => p,
        Ok(None) => return Err((StatusCode::NOT_FOUND, "project_not_found", None)),
        Err(err) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            ));
        }
    };

    let sessions = match state.db.workspace_session_states(workspace_id) {
        Ok(rows) => rows,
        Err(err) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            ));
        }
    };
    if sessions.iter().any(|(_, status)| status == "running") {
        return Err((
            StatusCode::CONFLICT,
            "session_running",
            Some("a session in this workspace is running".to_string()),
        ));
    }

    if let Err(err) = crate::workspace_remove::ensure_inside_managed_root(
        data_dir,
        &ws.project_id,
        &PathBuf::from(&ws.path),
    ) {
        let (s, c, m) = lifecycle_err_status(&err);
        return Err((s, c, Some(m)));
    }
    // Only a branch mahcode created is ever deleted, never the live HEAD branch.
    let owned_branch = state
        .db
        .workspace_owned_branch(workspace_id)
        .ok()
        .flatten();
    if let Err(err) = remove_managed_worktree(
        &PathBuf::from(&project.path),
        &PathBuf::from(&ws.path),
        owned_branch.as_deref(),
        ws.base_ref.as_deref(),
        force,
    )
    .await
    {
        let (s, c, m) = lifecycle_err_status(&err);
        return Err((s, c, Some(m)));
    }

    if delete_sessions {
        for (session_id, _) in &sessions {
            match crate::routes_session_meta::delete_session_no_cleanup(
                state,
                &session_id.to_string(),
            )
            .await
            {
                Ok(_) | Err(crate::error::ServerError::NotFoundSession(_)) => {}
                Err(err) => {
                    return Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal_error",
                        Some(err.to_string()),
                    ));
                }
            }
        }
    }
    let detach_to = if delete_sessions {
        None
    } else {
        state
            .db
            .ensure_primary_workspace(&ws.project_id)
            .ok()
            .map(|p| p.id)
    };
    match state.db.delete_workspace_row(workspace_id, detach_to.as_deref()) {
        Ok(_) => {
            crate::workspace_events::publish_workspace_deleted(state, &ws);
            if let Some(primary) = detach_to.as_deref() {
                crate::workspace_events::publish_workspace_updated_by_id(state, primary);
            }
            Ok(())
        }
        Err(err) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        )),
    }
}

/// Best-effort cascade cleanup: for each workspace id, if it is a non-primary
/// managed workspace with zero remaining sessions, delete it via
/// [`delete_workspace_core`]. Failures (including git worktree removal errors)
/// are logged as warnings and never fail the caller or sweeper loop.
pub(crate) async fn cleanup_empty_managed_workspaces(
    state: &AppState,
    workspace_ids: impl IntoIterator<Item = String>,
) {
    cleanup_empty_managed_workspaces_in(state, &data_dir(), workspace_ids).await;
}

pub(crate) async fn cleanup_empty_managed_workspaces_in(
    state: &AppState,
    data_dir: &std::path::Path,
    workspace_ids: impl IntoIterator<Item = String>,
) {
    for workspace_id in workspace_ids {
        let ws = match state.db.get_workspace(&workspace_id) {
            Ok(Some(ws)) => ws,
            Ok(None) => continue,
            Err(err) => {
                tracing::warn!(%err, workspace_id = %workspace_id, "empty workspace cleanup: failed to load workspace");
                continue;
            }
        };
        if ws.kind != WorkspaceKind::Managed {
            continue;
        }
        let remaining = match state.db.workspace_session_states(&workspace_id) {
            Ok(rows) => rows.len(),
            Err(err) => {
                tracing::warn!(%err, workspace_id = %workspace_id, "empty workspace cleanup: failed to list sessions");
                continue;
            }
        };
        if remaining > 0 {
            continue;
        }
        if let Err((_, code, msg)) =
            delete_workspace_core_in(state, data_dir, &workspace_id, false, false).await
        {
            tracing::warn!(
                workspace_id = %workspace_id,
                code,
                detail = msg.as_deref().unwrap_or(""),
                "empty workspace cleanup: failed to delete managed workspace"
            );
        }
    }
}

pub async fn delete_workspace(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Query(query): Query<DeleteWorkspaceQuery>,
) -> Response {
    match delete_workspace_core(&state, &workspace_id, query.force, query.delete_sessions).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err((status, code, msg)) => err_resp(status, code, msg),
    }
}

pub async fn create_workspace_session(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<CreateWorkspaceSessionRequest>,
) -> Response {
    let ws = match state.db.get_workspace(&workspace_id) {
        Ok(Some(ws)) => ws,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "workspace_not_found", None),
        Err(err) => {
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    };
    let project = match state.db.get_project_by_id(&ws.project_id) {
        Ok(Some(project)) => project,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "project_not_found", None),
        Err(err) => {
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    };
    let session = match crate::session_launch::create_session_in_workspace(
        &state,
        &project,
        &ws,
        "coder",
        // A placeholder (not NULL) so the first message auto-titles the session.
        Some(PLACEHOLDER_SESSION_TITLE.to_string()),
        req.model,
    ) {
        Ok(session) => session,
        Err(err) => {
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    };
    (
        StatusCode::CREATED,
        Json(json!({ "session_id": session.id.to_string() })),
    )
        .into_response()
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/projects/{id}/workspaces",
            get(list_workspaces).post(create_workspace),
        )
        .route(
            "/api/workspaces/{id}",
            get(get_workspace)
                .patch(update_workspace)
                .delete(delete_workspace),
        )
        .route(
            "/api/workspaces/{id}/sessions",
            post(create_workspace_session),
        )
}
