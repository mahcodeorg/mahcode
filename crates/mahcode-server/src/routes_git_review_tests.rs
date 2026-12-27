//! Tests for [`crate::routes_git_review`].

use std::path::Path;
use std::process::Command as StdCommand;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::EventBus;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};
use crate::git_runner::DEFAULT_MAX_STDOUT_BYTES;
use crate::routes::{AppState, build_router};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    router: Router,
    state: AppState,
    project_id: String,
    workspace_id: String,
    repo_dir: TempDir,
    _data_dir: TempDir,
}

fn run_git_sync(repo: &Path, args: &[&str]) {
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
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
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

fn fixture_with_base_ref(base_ref: Option<&str>) -> Fixture {
    let data_dir = TempDir::new().expect("temp data dir");
    let repo_dir = init_temp_repo();
    let state = build_test_state(data_dir.path());
    let project_id = "proj-git-review".to_string();
    let project = ProjectRecord {
        id: project_id.clone(),
        path: repo_dir.path().to_str().unwrap().to_string(),
        name: "demo".to_string(),
        created_at: chrono::Utc::now(),
    };
    state.db.insert_project(&project).expect("project created");

    let ws_path = repo_dir.path().to_str().unwrap();
    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project_id,
            path: ws_path,
            kind: WorkspaceKind::Managed,
            name: "review-ws",
            display_name: None,
            base_ref,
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
        project_id,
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
async fn status_returns_branch_files_and_excludes_ignored() {
    let fx = fixture_with_base_ref(Some("main"));
    std::fs::write(fx.repo_dir.path().join(".gitignore"), "*.log\n").expect("write gitignore");
    run_git_sync(fx.repo_dir.path(), &["add", ".gitignore"]);
    run_git_sync(fx.repo_dir.path(), &["commit", "-m", "add gitignore"]);

    std::fs::write(fx.repo_dir.path().join("README.md"), "modified\n").expect("modify README");
    std::fs::write(fx.repo_dir.path().join("new.txt"), "untracked\n").expect("write untracked");
    std::fs::write(fx.repo_dir.path().join("debug.log"), "ignored\n").expect("write ignored");

    let (status, body) = send_json(
        &fx.router,
        Method::GET,
        &format!("/api/workspaces/{}/git/status", fx.workspace_id),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["branch"], "main");
    assert_eq!(body["ahead"], 0);
    assert_eq!(body["behind"], 0);
    let files = body["files"].as_array().expect("files array");
    assert_eq!(files.len(), 2);
    assert!(files.iter().any(|f| f["path"] == "README.md" && f["y"] == "M"));
    assert!(files.iter().any(|f| f["path"] == "new.txt" && f["x"] == "?"));
    assert!(!files.iter().any(|f| f["path"] == "debug.log"));
}

#[tokio::test]
async fn diff_supports_unstaged_staged_and_branch_scopes() {
    let fx = fixture_with_base_ref(Some("main"));

    // Create a feature branch and advance main independently to test merge-base.
    run_git_sync(fx.repo_dir.path(), &["checkout", "-b", "feature/test"]);
    std::fs::write(fx.repo_dir.path().join("feature.txt"), "committed on branch\n")
        .expect("write feature.txt");
    run_git_sync(fx.repo_dir.path(), &["add", "feature.txt"]);
    run_git_sync(fx.repo_dir.path(), &["commit", "-m", "branch commit"]);

    run_git_sync(fx.repo_dir.path(), &["checkout", "main"]);
    std::fs::write(fx.repo_dir.path().join("main_only.txt"), "on main\n")
        .expect("write main_only.txt");
    run_git_sync(fx.repo_dir.path(), &["add", "main_only.txt"]);
    run_git_sync(fx.repo_dir.path(), &["commit", "-m", "main commit"]);

    run_git_sync(fx.repo_dir.path(), &["checkout", "feature/test"]);

    // Staged change on README.md, unstaged change on feature.txt.
    std::fs::write(fx.repo_dir.path().join("README.md"), "staged change\n").expect("write README");
    run_git_sync(fx.repo_dir.path(), &["add", "README.md"]);
    std::fs::write(
        fx.repo_dir.path().join("feature.txt"),
        "committed on branch\nunstaged line\n",
    )
    .expect("modify feature.txt");

    // Unstaged diff
    let (st, unstaged) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?scope=unstaged&path=feature.txt",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(unstaged["truncated"], false);
    let unstaged_text = unstaged["diff"].as_str().unwrap();
    assert!(unstaged_text.contains("+unstaged line"));
    assert!(!unstaged_text.contains("staged change"));

    // Staged diff
    let (st, staged) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?scope=staged",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(staged["truncated"], false);
    let staged_text = staged["diff"].as_str().unwrap();
    assert!(staged_text.contains("+staged change"));
    assert!(!staged_text.contains("unstaged line"));

    // Branch diff (merge-base(main, HEAD) .. working tree) should include feature.txt and README.md
    // but NOT main_only.txt.
    let (st, branch) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?scope=branch",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let branch_text = branch["diff"].as_str().unwrap();
    assert!(branch_text.contains("feature.txt"));
    assert!(branch_text.contains("+staged change"));
    assert!(!branch_text.contains("main_only.txt"));
}

#[tokio::test]
async fn diff_branch_scope_without_base_ref_returns_422_invalid_branch() {
    let fx = fixture_with_base_ref(None);
    let (status, body) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?scope=branch",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_branch");
    assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));
}

#[tokio::test]
async fn stage_unstage_discard_round_trip_including_untracked() {
    let fx = fixture_with_base_ref(Some("main"));
    std::fs::write(fx.repo_dir.path().join("README.md"), "edited\n").expect("edit README");
    std::fs::write(fx.repo_dir.path().join("scratch.txt"), "temp\n").expect("create scratch");

    // Stage both
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/stage", fx.workspace_id),
        Some(json!({ "paths": ["README.md", "scratch.txt"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let files = body["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f["path"] == "README.md" && f["x"] == "M"));
    assert!(files.iter().any(|f| f["path"] == "scratch.txt" && f["x"] == "A"));

    // Unstage both
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/unstage", fx.workspace_id),
        Some(json!({ "paths": ["README.md", "scratch.txt"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let files = body["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f["path"] == "README.md" && f["y"] == "M"));
    assert!(files.iter().any(|f| f["path"] == "scratch.txt" && f["x"] == "?"));

    // Discard both (tracked restored, untracked removed)
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/discard", fx.workspace_id),
        Some(json!({ "paths": ["README.md", "scratch.txt"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["files"].as_array().unwrap().len(), 0);
    // Git may check files out with CRLF on Windows.
    let restored = std::fs::read_to_string(fx.repo_dir.path().join("README.md")).unwrap();
    assert_eq!(restored.replace("\r\n", "\n"), "hello\n");
    assert!(!fx.repo_dir.path().join("scratch.txt").exists());
}

#[tokio::test]
async fn unstage_works_on_unborn_head() {
    let data_dir = TempDir::new().expect("temp data dir");
    let repo_dir = TempDir::new().expect("empty repo dir");
    run_git_sync(repo_dir.path(), &["init", "-b", "main"]);
    std::fs::write(repo_dir.path().join("first.txt"), "hello\n").expect("write first.txt");
    run_git_sync(repo_dir.path(), &["add", "first.txt"]);

    let state = build_test_state(data_dir.path());
    let project = ProjectRecord {
        id: "proj-unborn".to_string(),
        path: repo_dir.path().to_str().unwrap().to_string(),
        name: "unborn".to_string(),
        created_at: chrono::Utc::now(),
    };
    state.db.insert_project(&project).expect("project");
    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project.id,
            path: repo_dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Primary,
            name: "unborn",
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("workspace");
    let router = build_router(state);

    let (st, body) = send_json(
        &router,
        Method::POST,
        &format!("/api/workspaces/{}/git/unstage", ws.id),
        Some(json!({ "paths": ["first.txt"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let files = body["files"].as_array().unwrap();
    assert!(files.iter().any(|f| f["path"] == "first.txt" && f["x"] == "?"));
}

#[tokio::test]
async fn path_traversal_and_empty_paths_return_422_invalid_path() {
    let fx = fixture_with_base_ref(Some("main"));

    for bad_path in ["../x", "/etc/passwd"] {
        let (st, body) = send_json(
            &fx.router,
            Method::GET,
            &format!(
                "/api/workspaces/{}/git/diff?path={bad_path}",
                fx.workspace_id
            ),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "diff path={bad_path}");
        assert_eq!(body["error"], "invalid_path");

        for action in ["stage", "unstage", "discard"] {
            let (st, body) = send_json(
                &fx.router,
                Method::POST,
                &format!("/api/workspaces/{}/git/{action}", fx.workspace_id),
                Some(json!({ "paths": [bad_path] })),
            )
            .await;
            assert_eq!(
                st,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{action} path={bad_path}"
            );
            assert_eq!(body["error"], "invalid_path");
        }
    }

    for action in ["stage", "unstage", "discard"] {
        let (st, body) = send_json(
            &fx.router,
            Method::POST,
            &format!("/api/workspaces/{}/git/{action}", fx.workspace_id),
            Some(json!({ "paths": [] })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"], "invalid_path");
    }
}

#[tokio::test]
async fn unknown_workspace_returns_404() {
    let fx = fixture_with_base_ref(Some("main"));
    let _ = (&fx.state, &fx.project_id);

    let (st, body) = send_json(
        &fx.router,
        Method::GET,
        "/api/workspaces/does-not-exist/git/status",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "workspace_not_found");

    let (st, body) = send_json(
        &fx.router,
        Method::GET,
        "/api/workspaces/does-not-exist/git/diff",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "workspace_not_found");

    for action in ["stage", "unstage", "discard"] {
        let (st, body) = send_json(
            &fx.router,
            Method::POST,
            &format!("/api/workspaces/does-not-exist/git/{action}"),
            Some(json!({ "paths": ["README.md"] })),
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(body["error"], "workspace_not_found");
    }
}

#[tokio::test]
async fn diff_truncates_at_512_kib_and_sets_truncated_flag() {
    let fx = fixture_with_base_ref(Some("main"));
    let big_content = "a123456789\n".repeat(60_000); // ~660 KiB
    std::fs::write(fx.repo_dir.path().join("big.txt"), &big_content).expect("write big.txt");
    run_git_sync(fx.repo_dir.path(), &["add", "big.txt"]);

    let (st, body) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?scope=staged",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["truncated"], true);
    let diff = body["diff"].as_str().unwrap();
    assert!(diff.len() <= DEFAULT_MAX_STDOUT_BYTES + 1024);
    assert!(diff.len() >= DEFAULT_MAX_STDOUT_BYTES - 1024);
}

#[tokio::test]
async fn diff_branch_scope_rejects_malicious_base_ref() {
    for bad_ref in ["--output=/tmp/x", "-x", "a..b"] {
        let fx = fixture_with_base_ref(Some(bad_ref));
        let (st, body) = send_json(
            &fx.router,
            Method::GET,
            &format!("/api/workspaces/{}/git/diff?scope=branch", fx.workspace_id),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "for ref {bad_ref}");
        assert_eq!(body["error"], "invalid_branch");
    }
}

#[tokio::test]
async fn discard_rejects_dot_and_pathspec_magic_without_wiping_workspace() {
    let fx = fixture_with_base_ref(Some("main"));
    std::fs::write(fx.repo_dir.path().join("README.md"), "dirty\n").expect("modify README");

    for bad in [".", "./", ":(top)README.md"] {
        let (st, body) = send_json(
            &fx.router,
            Method::POST,
            &format!("/api/workspaces/{}/git/discard", fx.workspace_id),
            Some(json!({ "paths": [bad] })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "for path {bad}");
        assert_eq!(body["error"], "invalid_path");
    }

    assert_eq!(
        std::fs::read_to_string(fx.repo_dir.path().join("README.md")).unwrap(),
        "dirty\n"
    );
}

#[tokio::test]
async fn diff_returns_synthetic_new_file_diff_for_untracked_regular_file() {
    let fx = fixture_with_base_ref(Some("main"));
    std::fs::write(fx.repo_dir.path().join("brand_new.txt"), "hello\nworld\n")
        .expect("write untracked file");

    let (st, body) = send_json(
        &fx.router,
        Method::GET,
        &format!(
            "/api/workspaces/{}/git/diff?path=brand_new.txt",
            fx.workspace_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let diff = body["diff"].as_str().unwrap();
    assert!(diff.contains("--- /dev/null"), "diff: {diff}");
    assert!(diff.contains("+++ b/brand_new.txt"), "diff: {diff}");
    assert!(diff.contains("+hello"), "diff: {diff}");

    // Symlink outside repo is not followed/diffed.
    let outside = TempDir::new().expect("outside dir");
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "top-secret\n").expect("write secret");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&secret, fx.repo_dir.path().join("link.txt"))
            .expect("create symlink");
        let (st, body) = send_json(
            &fx.router,
            Method::GET,
            &format!("/api/workspaces/{}/git/diff?path=link.txt", fx.workspace_id),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["diff"], "");
    }
}

#[tokio::test]
async fn discard_untracked_directory_without_trailing_slash_succeeds() {
    let fx = fixture_with_base_ref(Some("main"));
    let dir = fx.repo_dir.path().join("untracked_dir");
    std::fs::create_dir_all(&dir).expect("mkdir untracked_dir");
    std::fs::write(dir.join("nested.txt"), "temp\n").expect("write nested");

    let (st, _) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/git/discard", fx.workspace_id),
        Some(json!({ "paths": ["untracked_dir"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(!dir.exists());
}

#[tokio::test]
async fn api_error_from_git_error_emits_structured_code_for_missing_git_and_not_a_repo() {
    use axum::response::IntoResponse;
    use crate::git_runner::GitError;
    use crate::routes_git_review::ApiError;

    let not_found_resp = ApiError::from(GitError::Spawn(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "git not found",
    )))
    .into_response();
    assert_eq!(not_found_resp.status(), StatusCode::PRECONDITION_FAILED);
    let body_bytes = axum::body::to_bytes(not_found_resp.into_body(), 4096)
        .await
        .expect("body bytes");
    let body: serde_json::Value = serde_json::from_slice(&body_bytes).expect("json");
    assert_eq!(body["error"], "git_not_installed");
    assert_eq!(body["code"], "git_not_installed");

    let not_repo_resp = ApiError::from(GitError::NonZeroExit {
        status: Some(128),
        stderr_tail: "fatal: not a git repository (or any of the parent directories): .git"
            .to_string(),
    })
    .into_response();
    assert_eq!(not_repo_resp.status(), StatusCode::PRECONDITION_FAILED);
    let body_bytes = axum::body::to_bytes(not_repo_resp.into_body(), 4096)
        .await
        .expect("body bytes");
    let body: serde_json::Value = serde_json::from_slice(&body_bytes).expect("json");
    assert_eq!(body["error"], "not_a_git_repo");
    assert_eq!(body["code"], "not_a_git_repo");
}
