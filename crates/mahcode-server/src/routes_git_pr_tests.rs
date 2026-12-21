//! Tests for [`crate::routes_git_pr`].

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::IntoResponse;
use mahcode_core::EventBus;
use tempfile::TempDir;

use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};
use crate::gh_runner::GhRunOptions;
use crate::routes::{AppState, ConfiguredModel};
use crate::routes_git_pr::{
    CreatePrRequest, FixChecksRequest, create_workspace_git_pr_with, fetch_pr_checks,
    fetch_pr_info, fix_workspace_git_checks_with,
};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    state: AppState,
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

fn fixture() -> Fixture {
    let data_dir = TempDir::new().expect("temp data dir");
    let repo_dir = init_temp_repo();
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let terminals = Arc::new(TerminalRegistry::new(Some(data_dir.path().join("terminals"))));
    let mut models = BTreeMap::new();
    models.insert(
        "openai/gpt-4o-mini".to_string(),
        ConfiguredModel {
            name: Some("GPT-4o mini".to_string()),
            context_window_tokens: None,
            vision: None,
        },
    );
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(data_dir.path().join("transcripts"))),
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
    };

    let project = ProjectRecord {
        id: "proj-git-pr".to_string(),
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
            name: "pr-ws",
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
        state,
        workspace_id: ws.id,
        repo_dir,
        _data_dir: data_dir,
    }
}

fn write_fake_gh(dir: &Path, script_body: &str) -> GhRunOptions {
    let script_path = dir.join("gh");
    let full = format!("#!/bin/sh\n{script_body}\n");
    std::fs::write(&script_path, full).expect("write fake gh");
    let mut perms = std::fs::metadata(&script_path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script_path, perms).expect("chmod +x");
    GhRunOptions {
        gh_bin: Some(script_path),
        ..Default::default()
    }
}

#[tokio::test]
async fn view_pr_with_and_without_pr() {
    let fx = fixture();
    let bin_dir = TempDir::new().expect("bin dir");

    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
  cat <<'EOF'
{"number":42,"url":"https://github.com/org/repo/pull/42","state":"OPEN","statusCheckRollup":[
  {"conclusion":"SUCCESS"},
  {"conclusion":"NEUTRAL"},
  {"conclusion":"FAILURE"},
  {"status":"IN_PROGRESS"}
]}
EOF
  exit 0
fi
exit 1
"#,
    );

    let pr = fetch_pr_info(fx.repo_dir.path(), &opts)
        .await
        .map_err(|e| e.into_response().status())
        .expect("pr view ok")
        .expect("some pr");
    assert_eq!(pr.number, 42);
    assert_eq!(pr.state, "OPEN");
    assert_eq!(pr.checks_summary, "2 passed, 1 failed, 1 pending");

    let no_pr_opts = write_fake_gh(
        bin_dir.path(),
        r#"
echo "no pull requests found for branch \"feat/x\"" >&2
exit 1
"#,
    );
    let none_pr = fetch_pr_info(fx.repo_dir.path(), &no_pr_opts)
        .await
        .map_err(|e| e.into_response().status())
        .expect("no pr ok");
    assert!(none_pr.is_none());
}

#[tokio::test]
async fn checks_mapping_and_error_codes_412() {
    let fx = fixture();
    let bin_dir = TempDir::new().expect("bin dir");

    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then
  cat <<'EOF'
[
  {"name":"ci/build","state":"COMPLETED","conclusion":"SUCCESS","link":"https://github.com/org/repo/actions/runs/111/job/1"},
  {"name":"ci/lint","state":"COMPLETED","conclusion":"FAILURE","link":""}
]
EOF
  exit 0
fi
exit 1
"#,
    );
    let checks = fetch_pr_checks(fx.repo_dir.path(), &opts)
        .await
        .map_err(|e| e.into_response().status())
        .expect("checks ok");
    assert_eq!(checks.len(), 2);
    assert_eq!(
        checks[0].url.as_deref(),
        Some("https://github.com/org/repo/actions/runs/111/job/1")
    );
    assert_eq!(checks[1].url, None);

    // gh missing -> 412 gh_missing
    let missing_opts = GhRunOptions {
        gh_bin: Some(PathBuf::from("/nonexistent/gh-binary-xyz")),
        ..Default::default()
    };
    let err_resp = fetch_pr_info(fx.repo_dir.path(), &missing_opts)
        .await
        .unwrap_err()
        .into_response();
    assert_eq!(err_resp.status(), StatusCode::PRECONDITION_FAILED);
    let body = axum::body::to_bytes(err_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "gh_missing");

    // gh unauthenticated -> 412 gh_unauthenticated
    let unauth_opts = write_fake_gh(
        bin_dir.path(),
        r#"
echo "To get started with GitHub CLI, please run: gh auth login" >&2
exit 1
"#,
    );
    let err_resp = fetch_pr_info(fx.repo_dir.path(), &unauth_opts)
        .await
        .unwrap_err()
        .into_response();
    assert_eq!(err_resp.status(), StatusCode::PRECONDITION_FAILED);
    let body = axum::body::to_bytes(err_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "gh_unauthenticated");
}

#[tokio::test]
async fn create_pr_drafts_empty_title_and_body() {
    let fx = fixture();
    let bin_dir = TempDir::new().expect("bin dir");
    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "create" ]; then
  echo "https://github.com/org/repo/pull/99"
  exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
  echo '{"number":99,"url":"https://github.com/org/repo/pull/99","state":"OPEN","statusCheckRollup":[]}'
  exit 0
fi
exit 1
"#,
    );

    let pr = create_workspace_git_pr_with(
        &fx.state,
        &fx.workspace_id,
        CreatePrRequest::default(),
        &opts,
        |_state, _model, _req| {
            Box::pin(async {
                Ok(r#"{"title":"feat: drafted pr","body":"Drafted body"}"#.to_string())
            })
        },
    )
    .await
    .map_err(|e| e.into_response().status())
    .expect("create pr ok");

    assert_eq!(pr.number, 99);
    assert_eq!(pr.checks_summary, "no checks");
}

#[tokio::test]
async fn fix_checks_formats_prompt_with_150_line_log_tail_and_creates_session() {
    let fx = fixture();
    let bin_dir = TempDir::new().expect("bin dir");
    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then
  cat <<'EOF'
[
  {"name":"test-suite","state":"COMPLETED","conclusion":"FAILURE","link":"https://github.com/org/repo/actions/runs/555123/job/9"},
  {"name":"external-ci","state":"COMPLETED","conclusion":"FAILURE","link":"https://ci.example.com/build/77"},
  {"name":"lint","state":"COMPLETED","conclusion":"SUCCESS","link":"https://github.com/org/repo/actions/runs/555124/job/1"}
]
EOF
  exit 0
fi
if [ "$1" = "run" ] && [ "$2" = "view" ] && [ "$3" = "555123" ]; then
  i=1
  while [ "$i" -le 200 ]; do
    echo "log-line-$i"
    i=$((i + 1))
  done
  exit 0
fi
exit 1
"#,
    );

    let (resp, prompt) = fix_workspace_git_checks_with(
        &fx.state,
        &fx.workspace_id,
        FixChecksRequest { session_id: None },
        &opts,
        false,
    )
    .await
    .map_err(|e| e.into_response().status())
    .expect("fix checks ok");

    assert!(!resp.session_id.is_empty());
    assert!(prompt.starts_with("Fix the failing CI checks:"));
    assert!(prompt.contains("### test-suite (https://github.com/org/repo/actions/runs/555123/job/9)"));
    assert!(prompt.contains("### external-ci (https://ci.example.com/build/77)"));
    assert!(!prompt.contains("### lint"));
    // Tail of 200 lines capped at 150 lines: line 51..200 present, line 50 absent.
    assert!(!prompt.contains("log-line-50\n"));
    assert!(prompt.contains("log-line-51"));
    assert!(prompt.contains("log-line-200"));
}

#[tokio::test]
async fn create_pr_rejects_invalid_base_ref_and_accepts_remote_ref() {
    let fx = fixture();
    let bin_dir = TempDir::new().expect("bin dir");
    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "create" ]; then
  echo "https://github.com/org/repo/pull/100"
  exit 0
fi
if [ "$1" = "pr" ] && [ "$2" = "view" ]; then
  echo '{"number":100,"url":"https://github.com/org/repo/pull/100","state":"OPEN","statusCheckRollup":[]}'
  exit 0
fi
exit 1
"#,
    );

    for bad_base in ["--output=/tmp/x", "-x", "a..b"] {
        let err = create_workspace_git_pr_with(
            &fx.state,
            &fx.workspace_id,
            CreatePrRequest {
                title: Some("t".to_string()),
                body: Some("b".to_string()),
                base: Some(bad_base.to_string()),
                draft: None,
            },
            &opts,
            |_state, _model, _req| Box::pin(async { Ok(String::new()) }),
        )
        .await
        .unwrap_err()
        .into_response();
        assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = axum::body::to_bytes(err.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["error"], "invalid_branch");
    }

    for good_base in ["origin/main", "feature/x"] {
        let pr = create_workspace_git_pr_with(
            &fx.state,
            &fx.workspace_id,
            CreatePrRequest {
                title: Some("t".to_string()),
                body: Some("b".to_string()),
                base: Some(good_base.to_string()),
                draft: None,
            },
            &opts,
            |_state, _model, _req| Box::pin(async { Ok(String::new()) }),
        )
        .await
        .expect("valid base ref accepted");
        assert_eq!(pr.number, 100);
    }
}

#[test]
fn truncate_utf8_to_byte_limit_handles_multibyte_char_boundary() {
    // '€' is 3 bytes (E2 82 AC). With 4 bytes prefix + '€' = 7 bytes, limit 5 straddles '€'.
    let mut s = "abcd€ef".to_string();
    crate::routes_git_pr::truncate_utf8_to_byte_limit(&mut s, 5);
    assert_eq!(s, "abcd");
    assert!(s.len() <= 5);
}

#[test]
fn parse_drafted_pr_strips_markdown_fences() {
    let fenced_json = "```json\n{\"title\":\"feat: fence\",\"body\":\"Body text\"}\n```";
    assert_eq!(
        crate::routes_git_pr::parse_drafted_pr(fenced_json),
        ("feat: fence".to_string(), "Body text".to_string())
    );

    let fenced_plain = "```\n{\"title\":\"fix: plain\",\"body\":\"Details\"}\n```";
    assert_eq!(
        crate::routes_git_pr::parse_drafted_pr(fenced_plain),
        ("fix: plain".to_string(), "Details".to_string())
    );
}

#[tokio::test]
async fn fix_checks_binds_new_session_to_non_primary_workspace() {
    let fx = fixture();
    let wt_dir = TempDir::new().expect("wt dir");
    let non_primary = fx
        .state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: "proj-git-pr",
            path: wt_dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "wt-fix",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("non-primary workspace");

    let bin_dir = TempDir::new().expect("bin dir");
    let opts = write_fake_gh(
        bin_dir.path(),
        r#"
if [ "$1" = "pr" ] && [ "$2" = "checks" ]; then
  echo '[{"name":"ci","state":"COMPLETED","conclusion":"FAILURE","link":""}]'
  exit 0
fi
exit 1
"#,
    );

    let (resp, _) = fix_workspace_git_checks_with(
        &fx.state,
        &non_primary.id,
        FixChecksRequest { session_id: None },
        &opts,
        false,
    )
    .await
    .expect("fix checks ok");

    let sid: mahcode_core::SessionId = resp.session_id.parse().expect("valid session id");
    let sess = fx
        .state
        .db
        .get_session(&sid)
        .expect("db ok")
        .expect("session exists");
    assert_eq!(sess.workspace_id.as_deref(), Some(non_primary.id.as_str()));
    assert_eq!(
        sess.working_dir.as_deref(),
        Some(non_primary.path.as_str())
    );
}
