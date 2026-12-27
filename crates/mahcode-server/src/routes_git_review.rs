//! HTTP routes for per-workspace git status, diff, staging, unstaging, and discard (§4.2).

use std::path::PathBuf;

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::AppState;
use crate::db_workspaces::WorkspaceRecord;
use crate::git_runner::{
    GitError, GitRunOptions, git_status, run_git, run_git_raw, validate_repo_relative_path,
};
use crate::workspace_create::validate_branch_name;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusFileDto {
    pub path: String,
    pub x: String,
    pub y: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renamed_from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusResponse {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<GitStatusFileDto>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitDiffScope {
    #[default]
    Unstaged,
    Staged,
    Branch,
}

#[derive(Debug, Deserialize)]
pub struct GitDiffQuery {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub scope: GitDiffScope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffResponse {
    pub diff: String,
    pub truncated: bool,
}

#[derive(Debug, Deserialize)]
pub struct GitPathsRequest {
    pub paths: Vec<String>,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: Option<String>,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, code: &'static str, message: Option<String>) -> Self {
        Self {
            status,
            code,
            message,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = match self.message {
            Some(msg) if !msg.is_empty() => {
                json!({ "error": self.code, "code": self.code, "message": msg })
            }
            _ => json!({ "error": self.code, "code": self.code }),
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<GitError> for ApiError {
    fn from(err: GitError) -> Self {
        if err.is_not_found() {
            return Self::new(
                StatusCode::PRECONDITION_FAILED,
                "git_not_installed",
                Some("Git is not installed on this machine.".to_string()),
            );
        }
        if err.is_not_a_git_repo() {
            return Self::new(
                StatusCode::PRECONDITION_FAILED,
                "not_a_git_repo",
                Some("This folder is not a Git repository.".to_string()),
            );
        }
        match err {
            GitError::InvalidPath { path, reason } => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_path",
                Some(format!("{reason}: {path}")),
            ),
            GitError::NonZeroExit { stderr_tail, .. } => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(stderr_tail))
            }
            GitError::Timeout {
                timeout,
                stderr_tail,
            } => {
                let msg = if stderr_tail.is_empty() {
                    format!("git timed out after {timeout:?}")
                } else {
                    stderr_tail
                };
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(msg))
            }
            GitError::Spawn(io_err) => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "git_failed",
                Some(io_err.to_string()),
            ),
            GitError::Parse(msg) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(msg))
            }
        }
    }
}

pub(crate) fn load_workspace(
    state: &AppState,
    workspace_id: &str,
) -> Result<WorkspaceRecord, ApiError> {
    match state.db.get_workspace(workspace_id) {
        Ok(Some(ws)) => Ok(ws),
        Ok(None) => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "workspace_not_found",
            None,
        )),
        Err(err) => Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        )),
    }
}

fn validate_paths(paths: &[String]) -> Result<Vec<&str>, ApiError> {
    if paths.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_path",
            Some("paths must not be empty".to_string()),
        ));
    }
    let mut validated = Vec::with_capacity(paths.len());
    for p in paths {
        validated.push(validate_repo_relative_path(p)?);
    }
    Ok(validated)
}

pub(crate) async fn fetch_status(repo: &std::path::Path) -> Result<GitStatusResponse, ApiError> {
    let raw = git_status(repo).await?;
    let files = raw
        .files
        .into_iter()
        .filter(|f| f.x != "!" && f.y != "!")
        .map(|f| GitStatusFileDto {
            path: f.path,
            x: f.x,
            y: f.y,
            renamed_from: f.renamed_from,
        })
        .collect();
    Ok(GitStatusResponse {
        branch: raw.branch,
        ahead: raw.ahead,
        behind: raw.behind,
        files,
    })
}

async fn has_head(repo: &std::path::Path) -> Result<bool, GitError> {
    let out = run_git_raw(
        repo,
        &["rev-parse", "--verify", "--quiet", "HEAD"],
        &GitRunOptions::default(),
    )
    .await?;
    if out.timed_out {
        return Err(GitError::Timeout {
            timeout: crate::git_runner::DEFAULT_GIT_TIMEOUT,
            stderr_tail: out.stderr_tail(),
        });
    }
    Ok(out.status == Some(0))
}

/// `GET /api/workspaces/{id}/git/status`
pub async fn get_workspace_git_status(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    Ok(Json(fetch_status(&repo).await?))
}

async fn diff_untracked_file(
    repo: &std::path::Path,
    rel_path: &str,
) -> Result<GitDiffResponse, ApiError> {
    let full_path = repo.join(rel_path);
    let Ok(meta) = std::fs::symlink_metadata(&full_path) else {
        return Ok(GitDiffResponse {
            diff: String::new(),
            truncated: false,
        });
    };
    if !meta.file_type().is_file() {
        return Ok(GitDiffResponse {
            diff: String::new(),
            truncated: false,
        });
    }
    let repo_canon = std::fs::canonicalize(repo).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "git_failed",
            Some(e.to_string()),
        )
    })?;
    let file_canon = std::fs::canonicalize(&full_path).map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "git_failed",
            Some(e.to_string()),
        )
    })?;
    if !file_canon.starts_with(&repo_canon) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_path",
            Some(format!("path escapes repository root: {rel_path}")),
        ));
    }

    let opts = GitRunOptions::default();
    let output = run_git_raw(
        repo,
        &["diff", "--no-index", "--", "/dev/null", rel_path],
        &opts,
    )
    .await?;
    if output.timed_out {
        return Err(GitError::Timeout {
            timeout: opts.timeout,
            stderr_tail: output.stderr_tail(),
        }
        .into());
    }
    match output.status {
        Some(0) | Some(1) => Ok(GitDiffResponse {
            diff: output.stdout_lossy().into_owned(),
            truncated: output.truncated,
        }),
        status => Err(GitError::NonZeroExit {
            status,
            stderr_tail: output.stderr_tail(),
        }
        .into()),
    }
}

/// `GET /api/workspaces/{id}/git/diff`
pub async fn get_workspace_git_diff(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Query(query): Query<GitDiffQuery>,
) -> Result<Json<GitDiffResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let repo = PathBuf::from(&ws.path);

    let validated_path = match query.path.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => Some(validate_repo_relative_path(p)?),
        None => None,
    };

    if query.scope == GitDiffScope::Unstaged
        && let Some(p) = validated_path
    {
        let status = git_status(&repo).await?;
        let is_untracked = status.files.iter().any(|f| {
            f.x == "?"
                && f.y == "?"
                && (f.path == p || (f.path.ends_with('/') && p.starts_with(&f.path)))
        });
        if is_untracked {
            return Ok(Json(diff_untracked_file(&repo, p).await?));
        }
    }

    let mut args: Vec<String> = vec!["diff".to_string()];
    match query.scope {
        GitDiffScope::Unstaged => {}
        GitDiffScope::Staged => {
            args.push("--cached".to_string());
        }
        GitDiffScope::Branch => {
            let base_ref = ws
                .base_ref
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ApiError::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "invalid_branch",
                        Some("workspace has no base_ref configured".to_string()),
                    )
                })?;
            validate_branch_name(base_ref).map_err(|_| {
                ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_branch",
                    Some(format!("invalid branch name: {base_ref}")),
                )
            })?;
            let commit_ref = format!("{base_ref}^{{commit}}");
            run_git(
                &repo,
                &["rev-parse", "--verify", "--end-of-options", &commit_ref],
            )
            .await
            .map_err(|err| match err {
                GitError::NonZeroExit { stderr_tail, .. } => ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_branch",
                    Some(stderr_tail),
                ),
                other => other.into(),
            })?;
            let merge_base_out =
                run_git(&repo, &["merge-base", "--end-of-options", base_ref, "HEAD"])
                    .await
                    .map_err(|err| match err {
                        GitError::NonZeroExit { stderr_tail, .. } => ApiError::new(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "invalid_branch",
                            Some(stderr_tail),
                        ),
                        other => other.into(),
                    })?;
            let merge_base = merge_base_out.stdout_lossy().trim().to_string();
            args.push("--end-of-options".to_string());
            args.push(merge_base);
        }
    }

    if let Some(p) = validated_path {
        args.push("--".to_string());
        args.push(p.to_string());
    }

    let output = run_git(&repo, &args).await?;
    Ok(Json(GitDiffResponse {
        diff: output.stdout_lossy().into_owned(),
        truncated: output.truncated,
    }))
}

/// `POST /api/workspaces/{id}/git/stage`
pub async fn stage_workspace_git_paths(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<GitPathsRequest>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let validated = validate_paths(&req.paths)?;
    let repo = PathBuf::from(&ws.path);

    let mut args = vec!["add", "--"];
    args.extend_from_slice(&validated);
    run_git(&repo, &args).await?;

    Ok(Json(fetch_status(&repo).await?))
}

/// `POST /api/workspaces/{id}/git/unstage`
pub async fn unstage_workspace_git_paths(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<GitPathsRequest>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let validated = validate_paths(&req.paths)?;
    let repo = PathBuf::from(&ws.path);

    let mut restore_args = vec!["restore", "--staged", "--"];
    restore_args.extend_from_slice(&validated);
    if let Err(err) = run_git(&repo, &restore_args).await {
        match err {
            GitError::NonZeroExit { .. } if !has_head(&repo).await? => {
                let mut reset_args = vec!["reset", "-q", "--"];
                reset_args.extend_from_slice(&validated);
                run_git(&repo, &reset_args).await?;
            }
            other => return Err(other.into()),
        }
    }

    Ok(Json(fetch_status(&repo).await?))
}

/// `POST /api/workspaces/{id}/git/discard`
pub async fn discard_workspace_git_paths(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<GitPathsRequest>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let validated = validate_paths(&req.paths)?;
    let repo = PathBuf::from(&ws.path);

    let status = git_status(&repo).await?;
    let mut tracked = Vec::new();
    let mut untracked = Vec::new();
    for path in validated {
        let path_trimmed = path.trim_end_matches('/');
        let is_untracked = status.files.iter().any(|f| {
            if f.x != "?" || f.y != "?" {
                return false;
            }
            let f_trimmed = f.path.trim_end_matches('/');
            f_trimmed == path_trimmed
                || (f.path.ends_with('/') && path.starts_with(&f.path))
        });
        if is_untracked {
            untracked.push(path);
        } else {
            tracked.push(path);
        }
    }

    if !tracked.is_empty() {
        let mut restore_args = vec!["restore", "--worktree", "--"];
        restore_args.extend_from_slice(&tracked);
        run_git(&repo, &restore_args).await?;
    }
    for path in untracked {
        let is_dir = path.ends_with('/') || repo.join(path).is_dir();
        let flag = if is_dir { "-fd" } else { "-f" };
        run_git(&repo, &["clean", flag, "--", path]).await?;
    }

    Ok(Json(fetch_status(&repo).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/workspaces/{id}/git/status",
            get(get_workspace_git_status),
        )
        .route(
            "/api/workspaces/{id}/git/diff",
            get(get_workspace_git_diff),
        )
        .route(
            "/api/workspaces/{id}/git/stage",
            post(stage_workspace_git_paths),
        )
        .route(
            "/api/workspaces/{id}/git/unstage",
            post(unstage_workspace_git_paths),
        )
        .route(
            "/api/workspaces/{id}/git/discard",
            post(discard_workspace_git_paths),
        )
}
