//! Git branch inspection, checkout, and isolated worktree management per session.

use std::path::{Path, PathBuf};

use axum::extract::{Path as AxumPath, State};
use axum::response::Json;
use axum::routing::{get, post};
use axum::Router;
use mahcode_core::{Session, SessionId, SessionStatus, SystemEvent};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::routes::parse_session_id;
use crate::{AppState, Database, ProjectRecord, ServerError, SessionRecord};

/// Return the effective workspace directory for `session`: its own
/// `working_dir` override (e.g. an isolated git worktree) if set, otherwise
/// `project.path`.
pub(crate) fn resolve_session_workspace(
    project: &ProjectRecord,
    session: &SessionRecord,
) -> PathBuf {
    session
        .working_dir
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&project.path))
}

/// Root directory where mahcode-managed git worktrees are created.
pub(crate) fn worktrees_root() -> PathBuf {
    crate::daemon::default_data_dir().join("worktrees")
}

/// Mount git branch & worktree routes onto the main server router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/sessions/{id}/git", get(get_session_git))
        .route(
            "/api/sessions/{id}/git/checkout",
            post(checkout_session_branch),
        )
        .route(
            "/api/sessions/{id}/git/worktree",
            post(create_session_worktree),
        )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionGitStatus {
    pub is_git_repo: bool,
    pub current_branch: Option<String>,
    pub branches: Vec<String>,
    pub is_dirty: bool,
    pub is_worktree: bool,
    pub working_dir: String,
    pub has_messages: bool,
}

#[derive(Debug, Deserialize)]
pub struct CheckoutBranchRequest {
    pub branch: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct CreateWorktreeRequest {
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub branch_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateWorktreeResponse {
    pub session: SessionRecord,
    pub git: SessionGitStatus,
    pub created_new_session: bool,
}

/// `GET /api/sessions/:id/git` — inspect git repo, current branch, local branches, and worktree state.
pub(crate) async fn get_session_git(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<SessionGitStatus>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let (session, project) = load_session_and_project(&state, &session_id, &id)?;
    let workspace = resolve_session_workspace(&project, &session);
    let has_messages = state.db.session_has_messages(&session_id)?;
    let status = inspect_git_status(&workspace, session.working_dir.is_some(), has_messages).await?;
    Ok(Json(status))
}

/// `POST /api/sessions/:id/git/checkout` — switch branch in place when the working tree is clean.
pub(crate) async fn checkout_session_branch(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<CheckoutBranchRequest>,
) -> Result<Json<SessionGitStatus>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let turn_lock = state.db.turn_lock(session_id);
    let _turn_guard = turn_lock
        .try_lock()
        .map_err(|_| ServerError::SessionBusy(id.clone()))?;
    let (session, project) = load_session_and_project(&state, &session_id, &id)?;
    if session.status == SessionStatus::Running {
        return Err(ServerError::SessionBusy(id));
    }
    let branch = validate_branch_name(&payload.branch)?;
    let workspace = resolve_session_workspace(&project, &session);
    let has_messages = state.db.session_has_messages(&session_id)?;

    let current = inspect_git_status(&workspace, session.working_dir.is_some(), has_messages).await?;
    if !current.is_git_repo {
        return Err(ServerError::NotAGitRepo);
    }
    if current.is_dirty {
        return Err(ServerError::BadRequest(
            "working tree has uncommitted changes; work in a new worktree instead".into(),
        ));
    }
    if !current.branches.iter().any(|b| b == &branch) {
        return Err(ServerError::BadRequest(format!(
            "local branch not found: {branch}"
        )));
    }

    run_git(&workspace, &["checkout", &branch]).await?;
    let updated =
        inspect_git_status(&workspace, session.working_dir.is_some(), has_messages).await?;
    Ok(Json(updated))
}

/// `POST /api/sessions/:id/git/worktree` — create an isolated git worktree for this session
/// (or a fresh session in that worktree if this session already has messages or its own worktree).
pub(crate) async fn create_session_worktree(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(payload): Json<CreateWorktreeRequest>,
) -> Result<Json<CreateWorktreeResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let turn_lock = state.db.turn_lock(session_id);
    let _turn_guard = turn_lock
        .try_lock()
        .map_err(|_| ServerError::SessionBusy(id.clone()))?;
    let (session, project) = load_session_and_project(&state, &session_id, &id)?;
    if session.status == SessionStatus::Running {
        return Err(ServerError::SessionBusy(id));
    }

    let project_path = PathBuf::from(&project.path);
    match git_repo_state(&project_path).await {
        GitRepoState::Repo => {}
        GitRepoState::GitNotInstalled => return Err(ServerError::GitNotInstalled),
        GitRepoState::NotRepo => return Err(ServerError::NotAGitRepo),
    }

    let base_branch = match payload.base_branch.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(branch) => validate_branch_name(branch)?,
        None => current_branch(&project_path)
            .await
            .unwrap_or_else(|| "HEAD".to_string()),
    };

    let has_messages = state.db.session_has_messages(&session_id)?;
    let attach_to_existing = !has_messages && session.working_dir.is_none();

    let target_session_id = if attach_to_existing {
        session.id
    } else {
        SessionId::new()
    };

    let short_id: String = target_session_id
        .to_string()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let new_branch = match payload.branch_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => validate_branch_name(name)?,
        None => unique_worktree_branch(&project_path, &format!("mahcode/wt-{short_id}")).await,
    };

    let worktree_dir = worktrees_root().join(&project.id).join(&short_id);
    if let Some(parent) = worktree_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let worktree_str = worktree_dir.to_string_lossy().to_string();

    if let Err(err) = run_git(
        &project_path,
        &[
            "worktree",
            "add",
            "-b",
            &new_branch,
            &worktree_str,
            &base_branch,
        ],
    )
    .await
    {
        if let Some(parent) = worktree_dir.parent() {
            let _ = std::fs::remove_dir(parent);
        }
        return Err(err);
    }

    copy_env_files(&project_path, &worktree_dir);

    let (result_session, created_new_session) = if attach_to_existing {
        state
            .db
            .update_session_working_dir(&session.id, Some(&worktree_str))?;
        let updated = state
            .db
            .get_session(&session.id)?
            .ok_or_else(|| ServerError::NotFoundSession(session.id.to_string()))?;
        (updated, false)
    } else {
        let mut new_sess = Session::new(&session.agent, &project.id, None);
        new_sess.id = target_session_id;
        new_sess.status = SessionStatus::Idle;
        state.db.insert_session(&new_sess)?;
        state.db.carry_section(&session.id, &new_sess.id)?;
        if let Some(model) = session.selected_model.as_deref() {
            let _ = state
                .db
                .update_session_selected_model(&new_sess.id, Some(model));
        }
        state
            .db
            .update_session_working_dir(&new_sess.id, Some(&worktree_str))?;
        let created = state
            .db
            .get_session(&new_sess.id)?
            .ok_or_else(|| ServerError::NotFoundSession(new_sess.id.to_string()))?;
        let _ = state
            .event_bus
            .publish(SystemEvent::SessionCreated {
                session_id: created.id,
            });
        (created, true)
    };

    let git = inspect_git_status(&worktree_dir, true, false).await?;
    Ok(Json(CreateWorktreeResponse {
        session: result_session,
        git,
        created_new_session,
    }))
}

/// Best-effort cleanup of a mahcode-managed worktree when a session is deleted.
/// Only removes worktrees under [`worktrees_root()`] when no other session
/// references them and the worktree has no uncommitted changes.
pub(crate) async fn cleanup_session_worktree(
    db: &Database,
    project_path: &str,
    working_dir: &str,
) {
    let path = PathBuf::from(working_dir);
    let root = worktrees_root();
    if !path.exists() || !root.exists() {
        return;
    }
    let (Ok(canon_path), Ok(canon_root)) = (path.canonicalize(), root.canonicalize()) else {
        return;
    };
    if !canon_path.starts_with(&canon_root) || canon_path == canon_root {
        return;
    }
    if db.any_session_uses_working_dir(working_dir).unwrap_or(true) {
        return;
    }
    let Ok(dirty) = git_is_dirty(&canon_path).await else {
        return;
    };
    if dirty {
        tracing::info!(
            working_dir,
            "skipping worktree cleanup because uncommitted changes remain"
        );
        return;
    }
    let path_str = canon_path.to_string_lossy().to_string();
    let _ = Command::new("git")
        .args(["-C", project_path, "worktree", "remove", &path_str])
        .output()
        .await;
}

fn load_session_and_project(
    state: &AppState,
    session_id: &SessionId,
    raw_id: &str,
) -> Result<(SessionRecord, ProjectRecord), ServerError> {
    let session = state
        .db
        .get_session(session_id)?
        .ok_or_else(|| ServerError::NotFoundSession(raw_id.to_string()))?;
    let project = state
        .db
        .get_project_by_id(&session.project_id)?
        .ok_or_else(|| ServerError::NotFoundProject(session.project_id.clone()))?;
    Ok((session, project))
}

fn validate_branch_name(raw: &str) -> Result<String, ServerError> {
    let branch = raw.trim();
    crate::workspace_create::validate_branch_name(branch)
        .map(|valid| valid.to_string())
        .map_err(|_| ServerError::BadRequest(format!("invalid git branch name: {branch}")))
}

enum GitRepoState {
    Repo,
    NotRepo,
    GitNotInstalled,
}

async fn git_repo_state(dir: &Path) -> GitRepoState {
    match Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .await
    {
        Ok(out) if out.status.success() => GitRepoState::Repo,
        Ok(_) => GitRepoState::NotRepo,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => GitRepoState::GitNotInstalled,
        Err(_) => GitRepoState::NotRepo,
    }
}

async fn current_branch(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if name.is_empty() || name == "HEAD" {
        None
    } else {
        Some(name)
    }
}

async fn git_is_dirty(dir: &Path) -> Result<bool, ServerError> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain"])
        .output()
        .await?;
    if !out.status.success() {
        return Err(ServerError::BadRequest("failed to inspect git status".into()));
    }
    Ok(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}

async fn list_local_branches(dir: &Path) -> Result<Vec<String>, ServerError> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .output()
        .await?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let mut branches: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    branches.sort();
    branches.dedup();
    Ok(branches)
}

async fn unique_worktree_branch(dir: &Path, base: &str) -> String {
    let existing = list_local_branches(dir).await.unwrap_or_default();
    if !existing.iter().any(|b| b == base) {
        return base.to_string();
    }
    for idx in 2..100 {
        let candidate = format!("{base}-{idx}");
        if !existing.iter().any(|b| b == &candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", uuid::Uuid::new_v4().simple())
}

async fn inspect_git_status(
    dir: &Path,
    is_worktree: bool,
    has_messages: bool,
) -> Result<SessionGitStatus, ServerError> {
    let working_dir = dir.to_string_lossy().to_string();
    match git_repo_state(dir).await {
        GitRepoState::Repo => {}
        GitRepoState::GitNotInstalled => return Err(ServerError::GitNotInstalled),
        GitRepoState::NotRepo => {
            return Ok(SessionGitStatus {
                is_git_repo: false,
                current_branch: None,
                branches: Vec::new(),
                is_dirty: false,
                is_worktree,
                working_dir,
                has_messages,
            });
        }
    }
    let current = current_branch(dir).await;
    let branches = list_local_branches(dir).await?;
    let is_dirty = git_is_dirty(dir).await.unwrap_or(false);
    Ok(SessionGitStatus {
        is_git_repo: true,
        current_branch: current,
        branches,
        is_dirty,
        is_worktree,
        working_dir,
        has_messages,
    })
}

async fn run_git(dir: &Path, args: &[&str]) -> Result<String, ServerError> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                ServerError::GitNotInstalled
            } else {
                ServerError::Io(err)
            }
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            stderr
        };
        return Err(ServerError::BadRequest(detail));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn copy_env_files(src: &Path, dst: &Path) {
    for name in [".env", "local.env"] {
        let from = src.join(name);
        let to = dst.join(name);
        if from.is_file() && !to.exists() {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

#[cfg(test)]
#[path = "routes_git_tests.rs"]
mod routes_git_tests;
