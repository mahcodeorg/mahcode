//! HTTP routes for per-workspace GitHub PR and CI checks via `gh` (§4.2).

use std::path::{Path as FsPath, PathBuf};

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use mahcode_core::{Message, SessionId};
use mahcode_provider::CompletionRequest;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::dispatch::resolve_provider_for_model;
use crate::engine_bridge_summary::{collect_summary_with_timeout, resolve_bridge_model};
use crate::gh_runner::{
    GhError, GhRunOptions, is_unauthenticated_stderr, run_gh_raw, run_gh_with,
};
use crate::git_runner::{GitRunOptions, run_git_raw, run_git_with};
use crate::routes_git_commit::{COMMIT_MESSAGE_DIFF_MAX_BYTES, SummarizeFuture};
use crate::routes_git_review::{ApiError, load_workspace};
use crate::session_launch::{create_session_in_workspace, spawn_user_turn};
use crate::workspace_create::validate_branch_name;

const MAX_FAILING_CHECKS: usize = 5;
const MAX_CHECK_LOG_LINES: usize = 150;
const PR_DRAFT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

const PR_DRAFT_SYSTEM_PROMPT: &str = "\
Draft a concise GitHub pull request title and description from the commit log and diff stat. \
Return ONLY a JSON object with string fields `title` (<= 72 chars) and `body` (markdown summary).";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrInfo {
    pub number: u64,
    pub url: String,
    pub state: String,
    pub checks_summary: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct CreatePrRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub draft: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrCheck {
    pub name: String,
    pub state: String,
    pub conclusion: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct FixChecksRequest {
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixChecksResponse {
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPrView {
    number: u64,
    url: String,
    state: String,
    #[serde(default)]
    status_check_rollup: Vec<GhCheckRollupItem>,
}

#[derive(Debug, Deserialize)]
struct GhCheckRollupItem {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhPrCheckRaw {
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    link: Option<String>,
}

impl From<GhError> for ApiError {
    fn from(err: GhError) -> Self {
        match err {
            GhError::Missing => Self::new(
                StatusCode::PRECONDITION_FAILED,
                "gh_missing",
                Some("gh CLI is not installed on the host".to_string()),
            ),
            GhError::Unauthenticated { stderr_tail } => Self::new(
                StatusCode::PRECONDITION_FAILED,
                "gh_unauthenticated",
                Some(stderr_tail),
            ),
            GhError::Timeout {
                timeout,
                stderr_tail,
            } => {
                let msg = if stderr_tail.is_empty() {
                    format!("gh timed out after {timeout:?}")
                } else {
                    stderr_tail
                };
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(msg))
            }
            GhError::NonZeroExit { stderr_tail, .. } => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(stderr_tail))
            }
            GhError::Spawn(io_err) => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "git_failed",
                Some(io_err.to_string()),
            ),
            GhError::Parse(msg) => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "git_failed", Some(msg))
            }
        }
    }
}

fn summarize_check_rollup(items: &[GhCheckRollupItem]) -> String {
    if items.is_empty() {
        return "no checks".to_string();
    }
    let (mut passed, mut failed, mut pending) = (0usize, 0usize, 0usize);
    for item in items {
        let conc = item.conclusion.as_deref().unwrap_or("");
        let st = item.state.as_deref().or(item.status.as_deref()).unwrap_or("");
        if matches!(conc, "SUCCESS" | "NEUTRAL" | "SKIPPED") || st == "SUCCESS" {
            passed += 1;
        } else if matches!(
            conc,
            "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" | "STALE"
        ) || matches!(st, "FAILURE" | "ERROR")
        {
            failed += 1;
        } else {
            pending += 1;
        }
    }
    let mut parts = Vec::new();
    if passed > 0 {
        parts.push(format!("{passed} passed"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if pending > 0 {
        parts.push(format!("{pending} pending"));
    }
    if parts.is_empty() {
        "no checks".to_string()
    } else {
        parts.join(", ")
    }
}

fn is_no_pr_stderr(stderr_tail: &str) -> bool {
    let lower = stderr_tail.to_ascii_lowercase();
    lower.contains("no pull requests found") || lower.contains("no open pull requests")
}

fn is_failing_check(check: &PrCheck) -> bool {
    let conc = check.conclusion.as_deref().unwrap_or("");
    let st = check.state.as_str();
    matches!(
        conc,
        "FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" | "STALE"
    ) || matches!(st, "FAILURE" | "ERROR" | "fail")
}

pub(crate) fn extract_actions_run_id(url: &str) -> Option<&str> {
    let marker = "/actions/runs/";
    let idx = url.find(marker)?;
    let rest = &url[idx + marker.len()..];
    let digits: &str = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))?;
    Some(digits)
}

pub(crate) fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub(crate) async fn fetch_pr_info(
    repo: &FsPath,
    gh_opts: &GhRunOptions,
) -> Result<Option<PrInfo>, ApiError> {
    let out = run_gh_raw(
        repo,
        &["pr", "view", "--json", "number,url,state,statusCheckRollup"],
        gh_opts,
    )
    .await?;
    if out.timed_out {
        return Err(GhError::Timeout {
            timeout: gh_opts.timeout,
            stderr_tail: out.stderr_tail(),
        }
        .into());
    }
    if out.status != Some(0) {
        let stderr_tail = out.stderr_tail();
        if is_unauthenticated_stderr(&stderr_tail) {
            return Err(GhError::Unauthenticated { stderr_tail }.into());
        }
        if is_no_pr_stderr(&stderr_tail) {
            return Ok(None);
        }
        return Err(GhError::NonZeroExit {
            status: out.status,
            stderr_tail,
        }
        .into());
    }
    let parsed: GhPrView = serde_json::from_slice(&out.stdout)
        .map_err(|e| GhError::Parse(format!("invalid gh pr view json: {e}")))?;
    Ok(Some(PrInfo {
        number: parsed.number,
        url: parsed.url,
        state: parsed.state,
        checks_summary: summarize_check_rollup(&parsed.status_check_rollup),
    }))
}

pub(crate) async fn fetch_pr_checks(
    repo: &FsPath,
    gh_opts: &GhRunOptions,
) -> Result<Vec<PrCheck>, ApiError> {
    let out = run_gh_raw(
        repo,
        &["pr", "checks", "--json", "name,state,conclusion,link"],
        gh_opts,
    )
    .await?;
    if out.timed_out {
        return Err(GhError::Timeout {
            timeout: gh_opts.timeout,
            stderr_tail: out.stderr_tail(),
        }
        .into());
    }
    if out.status != Some(0) {
        let stderr_tail = out.stderr_tail();
        if is_unauthenticated_stderr(&stderr_tail) {
            return Err(GhError::Unauthenticated { stderr_tail }.into());
        }
        // `gh pr checks` may exit 8 when checks are pending/failing even with JSON output.
        if out.stdout.trim_ascii().is_empty() {
            return Err(GhError::NonZeroExit {
                status: out.status,
                stderr_tail,
            }
            .into());
        }
    }
    let raw: Vec<GhPrCheckRaw> = serde_json::from_slice(&out.stdout)
        .map_err(|e| GhError::Parse(format!("invalid gh pr checks json: {e}")))?;
    Ok(raw
        .into_iter()
        .map(|c| PrCheck {
            name: c.name,
            state: c.state,
            conclusion: c.conclusion,
            url: c.link.filter(|l| !l.is_empty()),
        })
        .collect())
}

pub(crate) fn truncate_utf8_to_byte_limit(s: &mut String, max_bytes: usize) {
    if s.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

async fn collect_pr_context(repo: &FsPath, base: Option<&str>) -> String {
    let git_opts = GitRunOptions {
        max_stdout_bytes: COMMIT_MESSAGE_DIFF_MAX_BYTES,
        ..Default::default()
    };
    let verified_base = match base {
        Some(b) if validate_branch_name(b).is_ok() => {
            let commit_ref = format!("{b}^{{commit}}");
            let verified = run_git_raw(
                repo,
                &["rev-parse", "--verify", "--end-of-options", &commit_ref],
                &git_opts,
            )
            .await
            .is_ok_and(|o| o.status == Some(0));
            if verified { Some(b) } else { None }
        }
        _ => None,
    };
    let range = verified_base.map(|b| format!("{b}..HEAD"));
    let log_args: Vec<&str> = match range.as_deref() {
        Some(r) => vec!["log", "--oneline", "--end-of-options", r],
        None => vec!["log", "--oneline", "-n", "20"],
    };
    let log_out = run_git_raw(repo, &log_args, &git_opts).await;
    let log_text = log_out
        .ok()
        .filter(|o| o.status == Some(0))
        .map(|o| o.stdout_lossy().into_owned())
        .unwrap_or_default();

    let stat_text = if let Some(r) = range.as_deref() {
        run_git_with(repo, &["diff", "--stat", "--end-of-options", r], &git_opts)
            .await
            .map(|o| o.stdout_lossy().into_owned())
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut combined = format!("Commits:\n{log_text}\n\nDiff stat:\n{stat_text}");
    truncate_utf8_to_byte_limit(&mut combined, COMMIT_MESSAGE_DIFF_MAX_BYTES);
    combined
}

fn strip_markdown_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(after_open) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let Some(newline_idx) = after_open.find('\n') else {
        return trimmed;
    };
    let body_and_close = &after_open[newline_idx + 1..];
    if let Some(before_close) = body_and_close.trim_end().strip_suffix("```") {
        before_close.trim()
    } else {
        trimmed
    }
}

pub(crate) fn parse_drafted_pr(raw: &str) -> (String, String) {
    let unfenced = strip_markdown_fence(raw);
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(unfenced)
        && let Some(t) = val.get("title").and_then(|v| v.as_str())
    {
        let b = val.get("body").and_then(|v| v.as_str()).unwrap_or("");
        return (t.trim().to_string(), b.trim().to_string());
    }
    let mut lines = unfenced.lines();
    let title = lines.next().unwrap_or("Update").trim().to_string();
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    (title, body)
}

/// `GET /api/workspaces/{id}/git/pr`
pub async fn get_workspace_git_pr(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Result<Json<Option<PrInfo>>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    Ok(Json(fetch_pr_info(&repo, &GhRunOptions::default()).await?))
}

/// `POST /api/workspaces/{id}/git/pr`
pub async fn create_workspace_git_pr(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<CreatePrRequest>,
) -> Result<Json<PrInfo>, ApiError> {
    create_workspace_git_pr_with(
        &state,
        &workspace_id,
        req,
        &GhRunOptions::default(),
        |state, model_id, comp_req| {
            let provider = resolve_provider_for_model(state, &model_id);
            Box::pin(collect_summary_with_timeout(
                provider,
                comp_req,
                PR_DRAFT_TIMEOUT,
            ))
        },
    )
    .await
    .map(Json)
}

pub(crate) async fn create_workspace_git_pr_with<F>(
    state: &AppState,
    workspace_id: &str,
    req: CreatePrRequest,
    gh_opts: &GhRunOptions,
    summarize: F,
) -> Result<PrInfo, ApiError>
where
    F: FnOnce(&AppState, String, CompletionRequest) -> SummarizeFuture,
{
    let ws = load_workspace(state, workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    let base = req
        .base
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| ws.base_ref.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    if let Some(b) = base {
        validate_branch_name(b).map_err(|_| {
            ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_branch",
                Some(format!("invalid branch name: {b}")),
            )
        })?;
    }

    let mut title = req.title.unwrap_or_default().trim().to_string();
    let mut body = req.body.unwrap_or_default().trim().to_string();

    if title.is_empty() || body.is_empty() {
        let model_id = resolve_bridge_model(state, None).ok_or_else(|| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some("no native summary model configured".to_string()),
            )
        })?;
        let normalized = model_id
            .split_once('/')
            .map(|(_, slug)| slug.to_string())
            .unwrap_or_else(|| model_id.clone());
        let context = collect_pr_context(&repo, base).await;
        let sid = SessionId::new();
        let comp_req = CompletionRequest::new(
            normalized,
            vec![
                Message::system(sid, PR_DRAFT_SYSTEM_PROMPT),
                Message::user(sid, context),
            ],
        );
        let drafted = summarize(state, model_id, comp_req).await.map_err(|e| {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", Some(e))
        })?;
        let (draft_title, draft_body) = parse_drafted_pr(&drafted);
        if title.is_empty() {
            title = draft_title;
        }
        if body.is_empty() {
            body = draft_body;
        }
    }

    let mut args = vec![
        "pr".to_string(),
        "create".to_string(),
        "--title".to_string(),
        title,
        "--body".to_string(),
        body,
    ];
    if let Some(b) = base {
        args.push("--base".to_string());
        args.push(b.to_string());
    }
    if req.draft.unwrap_or(false) {
        args.push("--draft".to_string());
    }
    run_gh_with(&repo, &args, gh_opts).await?;

    fetch_pr_info(&repo, gh_opts).await?.ok_or_else(|| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "git_failed",
            Some("gh pr create succeeded but gh pr view returned no PR".to_string()),
        )
    })
}

/// `GET /api/workspaces/{id}/git/checks`
pub async fn get_workspace_git_checks(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Result<Json<Vec<PrCheck>>, ApiError> {
    let ws = load_workspace(&state, &workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    Ok(Json(fetch_pr_checks(&repo, &GhRunOptions::default()).await?))
}

/// `POST /api/workspaces/{id}/git/checks/fix`
pub async fn fix_workspace_git_checks(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<FixChecksRequest>,
) -> Result<Json<FixChecksResponse>, ApiError> {
    let (resp, _prompt) =
        fix_workspace_git_checks_with(&state, &workspace_id, req, &GhRunOptions::default(), true)
            .await?;
    Ok(Json(resp))
}

pub(crate) async fn fix_workspace_git_checks_with(
    state: &AppState,
    workspace_id: &str,
    req: FixChecksRequest,
    gh_opts: &GhRunOptions,
    dispatch_turn: bool,
) -> Result<(FixChecksResponse, String), ApiError> {
    let ws = load_workspace(state, workspace_id)?;
    let repo = PathBuf::from(&ws.path);
    let checks = fetch_pr_checks(&repo, gh_opts).await?;
    let failing: Vec<PrCheck> = checks
        .into_iter()
        .filter(is_failing_check)
        .take(MAX_FAILING_CHECKS)
        .collect();

    let mut sections = Vec::with_capacity(failing.len());
    for check in &failing {
        let mut section = match &check.url {
            Some(url) => format!("### {} ({url})", check.name),
            None => format!("### {}", check.name),
        };
        if let Some(url) = &check.url
            && let Some(run_id) = extract_actions_run_id(url)
            && let Ok(out) = run_gh_with(&repo, &["run", "view", run_id, "--log-failed"], gh_opts).await
        {
            let tail = tail_lines(&out.stdout_lossy(), MAX_CHECK_LOG_LINES);
            if !tail.is_empty() {
                section.push_str("\n```\n");
                section.push_str(&tail);
                section.push_str("\n```");
            }
        }
        sections.push(section);
    }

    let prompt = if sections.is_empty() {
        "Fix the failing CI checks.".to_string()
    } else {
        format!("Fix the failing CI checks:\n\n{}", sections.join("\n\n"))
    };

    let target_session_id = if let Some(raw_id) = req.session_id.as_deref() {
        let sid = raw_id.parse::<SessionId>().map_err(|_| {
            ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_session_id",
                Some(format!("invalid session_id: {raw_id}")),
            )
        })?;
        let exists = state.db.get_session(&sid).map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;
        if exists.is_none() {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "session_not_found",
                None,
            ));
        }
        sid
    } else {
        let project = state
            .db
            .get_project_by_id(&ws.project_id)
            .map_err(|e| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    Some(e.to_string()),
                )
            })?
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::NOT_FOUND,
                    "project_not_found",
                    None,
                )
            })?;
        let session = create_session_in_workspace(
            state,
            &project,
            &ws,
            "coder",
            Some("Fix failing CI checks".to_string()),
            None,
        )
        .map_err(|e| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(e.to_string()),
            )
        })?;
        session.id
    };

    if dispatch_turn {
        spawn_user_turn(state, target_session_id, prompt.clone(), None);
    }

    Ok((
        FixChecksResponse {
            session_id: target_session_id.to_string(),
        },
        prompt,
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/workspaces/{id}/git/pr",
            get(get_workspace_git_pr).post(create_workspace_git_pr),
        )
        .route(
            "/api/workspaces/{id}/git/checks",
            get(get_workspace_git_checks),
        )
        .route(
            "/api/workspaces/{id}/git/checks/fix",
            post(fix_workspace_git_checks),
        )
}
