//! HTTP routes for per-workspace git commit, commit-message drafting, and push (§4.2).

use std::future::Future;
use std::path::{Path as FsPath, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use mahcode_core::{Message, SessionId};
use mahcode_provider::CompletionRequest;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::dispatch::resolve_provider_for_model;
use crate::engine_bridge_summary::{collect_summary_with_timeout, resolve_bridge_model};
use crate::git_runner::{GitError, GitRunOptions, git_status, run_git, run_git_raw, run_git_with};
use crate::routes_git_review::{ApiError, GitStatusResponse, fetch_status, load_workspace};

/// Maximum staged diff bytes sent to the commit-message drafting model (200 KiB).
pub(crate) const COMMIT_MESSAGE_DIFF_MAX_BYTES: usize = 200 * 1024;

/// Timeout for drafting a commit message via the summary model.
const COMMIT_MESSAGE_TIMEOUT: Duration = Duration::from_secs(60);

/// Timeout for `git push`.
const GIT_PUSH_TIMEOUT: Duration = Duration::from_secs(120);

const COMMIT_MESSAGE_SYSTEM_PROMPT: &str = "\
Draft a concise git commit message from the staged diff. \
Use Conventional Commits style (`type(scope): subject` or `type: subject`) with a subject line \
of at most 72 characters, optionally followed by a blank line and a short body. \
Output only the commit message with no markdown fences or extra commentary.";

#[derive(Debug, Deserialize)]
pub struct GitCommitRequest {
    pub message: String,
    #[serde(default)]
    pub amend: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitResponse {
    pub commit: String,
    pub status: GitStatusResponse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitMessageResponse {
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct GitPushRequest {
    pub set_upstream: bool,
}

pub(crate) type SummarizeFuture = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

async fn has_staged_changes(repo: &FsPath) -> Result<bool, ApiError> {
    let opts = GitRunOptions::default();
    let out = run_git_raw(repo, &["diff", "--cached", "--quiet"], &opts).await?;
    if out.timed_out {
        return Err(GitError::Timeout {
            timeout: opts.timeout,
            stderr_tail: out.stderr_tail(),
        }
        .into());
    }
    match out.status {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        status => Err(GitError::NonZeroExit {
            status,
            stderr_tail: out.stderr_tail(),
        }
        .into()),
    }
}

/// `POST /api/workspaces/{id}/git/commit`
pub async fn commit_workspace_git(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<GitCommitRequest>,
) -> Result<Json<GitCommitResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let message = req.message.trim();
    if message.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_message",
            Some("commit message must not be empty".to_string()),
        ));
    }

    let repo = PathBuf::from(&ws.path);
    if !req.amend && !has_staged_changes(&repo).await? {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "nothing_staged",
            Some("nothing staged to commit".to_string()),
        ));
    }

    let mut args = vec!["-c", "core.editor=true", "commit", "-m", message];
    if req.amend {
        args.push("--amend");
    }
    run_git(&repo, &args).await?;

    let sha_out = run_git(&repo, &["rev-parse", "--short", "HEAD"]).await?;
    let commit = sha_out.stdout_lossy().trim().to_string();
    let status = fetch_status(&repo).await?;

    Ok(Json(GitCommitResponse { commit, status }))
}

/// `POST /api/workspaces/{id}/git/commit-message`
pub async fn draft_workspace_commit_message(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Result<Json<GitCommitMessageResponse>, ApiError> {
    draft_workspace_commit_message_with(&state, &workspace_id, |state, model_id, req| {
        let provider = resolve_provider_for_model(state, &model_id);
        Box::pin(collect_summary_with_timeout(
            provider,
            req,
            COMMIT_MESSAGE_TIMEOUT,
        ))
    })
    .await
    .map(Json)
}

/// Testable core of [`draft_workspace_commit_message`] with an injectable summarizer call.
pub(crate) async fn draft_workspace_commit_message_with<F>(
    state: &AppState,
    workspace_id: &str,
    summarize: F,
) -> Result<GitCommitMessageResponse, ApiError>
where
    F: FnOnce(&AppState, String, CompletionRequest) -> SummarizeFuture,
{
    let ws = load_workspace(state, workspace_id)?;
    let repo = PathBuf::from(&ws.path);

    let opts = GitRunOptions {
        max_stdout_bytes: COMMIT_MESSAGE_DIFF_MAX_BYTES,
        ..Default::default()
    };
    let diff_out = run_git_with(&repo, &["diff", "--cached"], &opts).await?;
    let diff_text = diff_out.stdout_lossy();
    if diff_text.trim().is_empty() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "nothing_staged",
            Some("nothing staged to draft a commit message".to_string()),
        ));
    }

    let selected_model_id = resolve_bridge_model(state, None).ok_or_else(|| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some("no native summary model configured".to_string()),
        )
    })?;

    let normalized_model = selected_model_id
        .split_once('/')
        .map(|(_, slug)| slug.to_string())
        .unwrap_or_else(|| selected_model_id.clone());

    let truncation_note = if diff_out.truncated {
        "\n\n[diff truncated at 200 KiB]"
    } else {
        ""
    };
    let request_session_id = SessionId::new();
    let request = CompletionRequest::new(
        normalized_model,
        vec![
            Message::system(request_session_id, COMMIT_MESSAGE_SYSTEM_PROMPT),
            Message::user(
                request_session_id,
                format!("Staged diff:\n\n{diff_text}{truncation_note}"),
            ),
        ],
    );

    let drafted = summarize(state, selected_model_id, request)
        .await
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", Some(err)))?;

    Ok(GitCommitMessageResponse {
        message: drafted.trim().to_string(),
    })
}

/// `POST /api/workspaces/{id}/git/push`
pub async fn push_workspace_git(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<GitPushRequest>,
) -> Result<Json<GitStatusResponse>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    let opts = GitRunOptions {
        timeout: GIT_PUSH_TIMEOUT,
        ..Default::default()
    };

    if req.set_upstream {
        let current = git_status(&repo).await?;
        let branch = current.branch.ok_or_else(|| {
            ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_branch",
                Some("cannot set upstream on detached HEAD".to_string()),
            )
        })?;
        run_git_with(&repo, &["push", "-u", "origin", &branch], &opts).await?;
    } else {
        run_git_with(&repo, &["push"], &opts).await?;
    }

    Ok(Json(fetch_status(&repo).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/workspaces/{id}/git/commit",
            post(commit_workspace_git),
        )
        .route(
            "/api/workspaces/{id}/git/commit-message",
            post(draft_workspace_commit_message),
        )
        .route("/api/workspaces/{id}/git/push", post(push_workspace_git))
}
