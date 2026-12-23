//! Tests for [`crate::routes_git_commit`].

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command as StdCommand;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Path as RoutePath, State};
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::response::IntoResponse;
use mahcode_core::EventBus;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::routes::{AppState, ConfiguredModel, build_router};
use crate::routes_git_commit::{
    draft_workspace_commit_message,
    COMMIT_MESSAGE_DIFF_MAX_BYTES, draft_workspace_commit_message_with,
};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    router: Router,
    state: AppState,
    workspace_id: String,
    repo_dir: TempDir,
    _data_dir: TempDir,
}

fn run_git_sync(repo: &Path, args: &[&str]) -> String {
    let out = StdCommand::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_temp_repo() -> TempDir {
    let dir = TempDir::new().expect("temp repo dir");
    run_git_sync(dir.path(), &["init", "-b", "main"]);
    run_git_sync(dir.path(), &["config", "user.name", "Test User"]);
    run_git_sync(dir.path(), &["config", "user.email", "test@example.com"]);
    std::fs::write(dir.path().join("README.md"), "hello\n").expect("write README");
    run_git_sync(dir.path(), &["add", "README.md"]);
    run_git_sync(dir.path(), &["commit", "-m", "initial commit"]);
    dir
}

fn build_test_state(data_dir: &Path) -> AppState {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let terminals = Arc::new(TerminalRegistry::new(Some(data_dir.join("terminals"))));
    let mut models = BTreeMap::new();
    models.insert(
        "anthropic/claude-haiku".to_string(),
        ConfiguredModel {
            name: Some("Claude Haiku".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    );
    models.insert(
        "openai/gpt-4o-mini".to_string(),
        ConfiguredModel {
            name: Some("GPT-4o mini".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    );
    AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(data_dir.join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: Some("openai/gpt-4o-mini".to_string()),
        max_provider_retries: 10,
        event_bus: EventBus::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals,
    }
}

fn fixture() -> Fixture {
    let data_dir = TempDir::new().expect("temp data dir");
    let repo_dir = init_temp_repo();
    let state = build_test_state(data_dir.path());
    let project = ProjectRecord {
        id: "proj-git-commit".to_string(),
        path: repo_dir.path().to_str().unwrap().to_string(),
        name: "demo".to_string(),
        created_at: chrono::Utc::now(),
    };
    state.db.insert_project(&project).expect("project created");

    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project.id,
            path: repo_dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "commit-ws",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("workspace created");

    Fixture {
        router: build_router(state.clone()),
        state,
        workspace_id: ws.id,
        repo_dir,
        _data_dir: data_dir,
    }
}

async fn send_json(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        Body::from(json_body.to_string())
    } else {
        Body::empty()
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json)
}

#[tokio::test]
async fn commit_creates_commit_and_handles_amend_empty_and_nothing_staged() {
    let fx = fixture();

    // Empty message -> 422 invalid_message
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/commit", fx.workspace_id),
        Some(json!({ "message": "   \n  " })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_message");

    // Nothing staged (and not amend) -> 409 nothing_staged
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/commit", fx.workspace_id),
        Some(json!({ "message": "chore: empty" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"], "nothing_staged");

    // Stage a change and commit
    std::fs::write(fx.repo_dir.path().join("README.md"), "updated\n").expect("write README");
    run_git_sync(fx.repo_dir.path(), &["add", "README.md"]);

    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/commit", fx.workspace_id),
        Some(json!({ "message": "feat: update readme" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let sha = body["commit"].as_str().expect("commit sha");
    assert!(!sha.is_empty());
    assert_eq!(body["status"]["branch"], "main");
    assert_eq!(body["status"]["files"].as_array().unwrap().len(), 0);
    assert_eq!(
        run_git_sync(fx.repo_dir.path(), &["log", "-1", "--pretty=%s"]),
        "feat: update readme"
    );

    // Amend with nothing staged is allowed
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/commit", fx.workspace_id),
        Some(json!({ "message": "feat: amended readme", "amend": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let amended_sha = body["commit"].as_str().expect("amended sha");
    assert_ne!(amended_sha, sha);
    assert_eq!(
        run_git_sync(fx.repo_dir.path(), &["log", "-1", "--pretty=%s"]),
        "feat: amended readme"
    );
}

#[tokio::test]
async fn commit_message_returns_409_when_nothing_staged() {
    let fx = fixture();
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/commit-message", fx.workspace_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"], "nothing_staged");
}

#[tokio::test]
async fn commit_message_drafts_using_handoff_model_and_caps_diff_at_200_kb() {
    let fx = fixture();
    fx.state
        .db
        .set_preference(HANDOFF_MODEL_PREF_KEY, "anthropic/claude-haiku")
        .expect("set handoff model pref");

    let big_line = "x".repeat(1024);
    let big_file = format!("{big_line}\n").repeat(250); // ~250 KiB > 200 KiB cap
    std::fs::write(fx.repo_dir.path().join("big.txt"), big_file).expect("write big.txt");
    run_git_sync(fx.repo_dir.path(), &["add", "big.txt"]);

    let captured = Arc::new(Mutex::new(None));
    let captured_ref = Arc::clone(&captured);

    let res = draft_workspace_commit_message_with(
        &fx.state,
        &fx.workspace_id,
        move |_state, model_id, req| {
            *captured_ref.lock().unwrap() = Some((model_id, req));
            Box::pin(async { Ok("feat: add big fixture".to_string()) })
        },
    )
    .await
    .map_err(|err| err.into_response().status())
    .expect("draft succeeds");

    assert_eq!(res.message, "feat: add big fixture");
    let (model_id, req) = captured.lock().unwrap().take().expect("captured call");
    assert_eq!(model_id, "anthropic/claude-haiku");
    assert_eq!(req.model, "claude-haiku");
    let user_msg = req
        .messages
        .iter()
        .find(|m| m.role == mahcode_core::Role::User)
        .expect("user message");
    assert!(user_msg.content.contains("[diff truncated at 200 KiB]"));
    assert!(user_msg.content.len() <= COMMIT_MESSAGE_DIFF_MAX_BYTES + 200);
}

#[tokio::test]
async fn push_pushes_to_local_bare_origin_and_rejects_detached_head() {
    let fx = fixture();
    let bare_dir = TempDir::new().expect("bare origin dir");
    run_git_sync(bare_dir.path(), &["init", "--bare"]);
    run_git_sync(
        fx.repo_dir.path(),
        &["remote", "add", "origin", bare_dir.path().to_str().unwrap()],
    );

    // Push with set_upstream: true
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/push", fx.workspace_id),
        Some(json!({ "set_upstream": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["branch"], "main");
    assert_eq!(body["ahead"], 0);

    // Make a second commit and push with set_upstream: false
    std::fs::write(fx.repo_dir.path().join("README.md"), "second\n").expect("write README");
    run_git_sync(fx.repo_dir.path(), &["add", "README.md"]);
    run_git_sync(fx.repo_dir.path(), &["commit", "-m", "second commit"]);

    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/push", fx.workspace_id),
        Some(json!({ "set_upstream": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["ahead"], 0);
    assert_eq!(
        run_git_sync(bare_dir.path(), &["log", "-1", "--pretty=%s", "main"]),
        "second commit"
    );

    // Detached HEAD with set_upstream: true -> 422 invalid_branch
    run_git_sync(fx.repo_dir.path(), &["checkout", "--detach", "HEAD"]);
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/push", fx.workspace_id),
        Some(json!({ "set_upstream": true })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_branch");
}

#[tokio::test]
async fn unknown_workspace_returns_404() {
    let fx = fixture();
    for (uri, body) in [
        (
            "/api/workspaces/missing/git/commit",
            Some(json!({ "message": "x" })),
        ),
        ("/api/workspaces/missing/git/commit-message", None),
        (
            "/api/workspaces/missing/git/push",
            Some(json!({ "set_upstream": false })),
        ),
    ] {
        let (st, resp) = send_json(&fx.router, Method::POST, uri, body).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "uri={uri}");
        assert_eq!(resp["error"], "workspace_not_found");
    }
}

/// The real handler, against a provider that fails once before answering. Real
/// time (one 3 s wait): a paused clock would expire git's own timeout.
#[tokio::test]
async fn commit_message_route_survives_a_temporary_provider_failure() {
    struct FailsOnce(std::sync::atomic::AtomicBool);

    #[async_trait::async_trait]
    impl mahcode_provider::LlmProvider for FailsOnce {
        fn provider_name(&self) -> &'static str {
            "fails-once"
        }

        async fn stream(
            &self,
            _: &mahcode_provider::CompletionRequest,
        ) -> Result<mahcode_provider::BoxStreamChunk, mahcode_provider::ProviderError> {
            if !self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return Err(mahcode_provider::ProviderError::RateLimit("busy".into()));
            }
            Ok(Box::pin(futures_util::stream::iter([Ok(
                mahcode_provider::StreamChunk::Content("feat: add file".into()),
            )])))
        }
    }

    let fx = fixture();
    std::fs::write(fx.repo_dir.path().join("a.txt"), "a").expect("write file");
    run_git_sync(fx.repo_dir.path(), &["add", "a.txt"]);
    let mut state = fx.state.clone();
    state.provider = Some(Arc::new(FailsOnce(Default::default())));
    state.default_model = Some("anthropic/claude-haiku".into());
    state
        .db
        .set_preference(HANDOFF_MODEL_PREF_KEY, "anthropic/claude-haiku")
        .expect("set model");

    let response = draft_workspace_commit_message(State(state), RoutePath(fx.workspace_id.clone()))
        .await
        .unwrap_or_else(|err| panic!("draft failed: {err:?}"));
    assert_eq!(response.0.message, "feat: add file");
}
