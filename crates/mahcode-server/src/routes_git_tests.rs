use std::path::Path;
use std::process::Command;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use mahcode_core::{Message, Session, SessionId, SessionStatus};
use serde_json::json;
use tempfile::TempDir;
use tower::ServiceExt;

use super::*;
use crate::routes_tests::{harness, response_json, seed_project};

fn init_git_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git command");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "Test User"]);
    std::fs::write(dir.join("README.md"), "# test\n").unwrap();
    std::fs::write(dir.join(".gitignore"), ".env\n").unwrap();
    run(&["add", "README.md", ".gitignore"]);
    run(&["commit", "-m", "init"]);
    run(&["branch", "feature/demo"]);
}

#[test]
fn resolve_session_workspace_prefers_working_dir() {
    let project = ProjectRecord {
        id: "p1".into(),
        path: "/repo/main".into(),
        name: "main".into(),
        created_at: Utc::now(),
    };
    let mut session = SessionRecord {
        id: SessionId::new(),
        project_id: "p1".into(),
        parent_session_id: None,
        agent: "coder".into(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        model_selected_at: None,
        last_outcome: None,
        inference_session_id: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
        status_changed_at: None,
        pinned_at: None,
        archived_at: None,
        ttl_seconds: None,
        automation_id: None,
        external_model: None,
        external_synced_at: None,
        working_dir: None,
        last_engine: None,
        migration_strategy: None,
        migration_summary_model: None,
        owner_session_id: None,
        hidden: false,
        permission_mode: None,
        workspace_id: None,
        last_read_at: None,
        unread: false,
        attention: None,
        quota_blocked: None,
    };
    assert_eq!(
        resolve_session_workspace(&project, &session),
        PathBuf::from("/repo/main")
    );
    session.working_dir = Some("   ".into());
    assert_eq!(
        resolve_session_workspace(&project, &session),
        PathBuf::from("/repo/main")
    );
    session.working_dir = Some("/tmp/wt-1".into());
    assert_eq!(
        resolve_session_workspace(&project, &session),
        PathBuf::from("/tmp/wt-1")
    );
}

#[tokio::test]
async fn git_status_and_checkout_handle_clean_and_dirty_trees() {
    let repo = TempDir::new().unwrap();
    init_git_repo(repo.path());

    let harness = harness().await;
    let project_id = seed_project(&harness.router, repo.path().to_str().unwrap(), "git-test").await;
    let session: SessionRecord = serde_json::from_value(
        response_json(
            &harness.router,
            Method::POST,
            "/api/sessions",
            Some(json!({ "project_id": project_id, "agent": "coder" }).to_string()),
        )
        .await,
    )
    .unwrap();

    let status: SessionGitStatus = serde_json::from_value(
        response_json(
            &harness.router,
            Method::GET,
            &format!("/api/sessions/{}/git", session.id),
            None,
        )
        .await,
    )
    .unwrap();
    assert!(status.is_git_repo);
    assert_eq!(status.current_branch.as_deref(), Some("main"));
    assert!(status.branches.contains(&"main".to_string()));
    assert!(status.branches.contains(&"feature/demo".to_string()));
    assert!(!status.is_dirty);
    assert!(!status.is_worktree);

    // Clean checkout succeeds.
    let switched: SessionGitStatus = serde_json::from_value(
        response_json(
            &harness.router,
            Method::POST,
            &format!("/api/sessions/{}/git/checkout", session.id),
            Some(json!({ "branch": "feature/demo" }).to_string()),
        )
        .await,
    )
    .unwrap();
    assert_eq!(switched.current_branch.as_deref(), Some("feature/demo"));

    // Dirty tree blocks checkout.
    std::fs::write(repo.path().join("README.md"), "# dirty\n").unwrap();
    let dirty_res = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/sessions/{}/git/checkout", session.id))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "branch": "main" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dirty_res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn create_worktree_attaches_to_empty_session_and_spawns_new_when_non_empty() {
    let repo = TempDir::new().unwrap();
    init_git_repo(repo.path());
    std::fs::write(repo.path().join(".env"), "FOO=bar\n").unwrap();

    let harness = harness().await;
    let project_id = seed_project(&harness.router, repo.path().to_str().unwrap(), "wt-test").await;
    let mut sess = Session::new("coder", &project_id, None);
    sess.status = SessionStatus::Idle;
    harness.state.db.insert_session(&sess).unwrap();

    // Empty session -> attaches worktree in place.
    let res1: CreateWorktreeResponse = serde_json::from_value(
        response_json(
            &harness.router,
            Method::POST,
            &format!("/api/sessions/{}/git/worktree", sess.id),
            Some("{}".to_string()),
        )
        .await,
    )
    .unwrap();
    assert!(!res1.created_new_session);
    assert_eq!(res1.session.id, sess.id);
    assert!(res1.git.is_worktree);
    let wt1 = PathBuf::from(res1.session.working_dir.as_ref().unwrap());
    assert!(wt1.exists());
    assert_eq!(std::fs::read_to_string(wt1.join(".env")).unwrap(), "FOO=bar\n");

    // Add a message and request another worktree -> creates a new session.
    harness
        .state
        .db
        .insert_message(&Message::user(sess.id, "hello"))
        .unwrap();

    let res2: CreateWorktreeResponse = serde_json::from_value(
        response_json(
            &harness.router,
            Method::POST,
            &format!("/api/sessions/{}/git/worktree", sess.id),
            Some("{}".to_string()),
        )
        .await,
    )
    .unwrap();
    assert!(res2.created_new_session);
    assert_ne!(res2.session.id, sess.id);
    assert!(res2.git.is_worktree);
    let wt2 = PathBuf::from(res2.session.working_dir.as_ref().unwrap());
    assert!(wt2.exists());

    // Deleting the clean session cleans up its mahcode-managed worktree.
    let del_res = harness
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/sessions/{}", res2.session.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_res.status(), StatusCode::NO_CONTENT);
    assert!(
        !wt2.exists(),
        "deleting clean worktree session should remove worktree"
    );

    // Best-effort cleanup of remaining test worktree.
    let _ = Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["worktree", "remove", "--force", wt1.to_str().unwrap()])
        .output();
}

#[tokio::test]
async fn server_error_git_variants_return_412_with_structured_code_and_message() {
    use axum::response::IntoResponse;

    for (err, expected_code) in [
        (ServerError::GitNotInstalled, "git_not_installed"),
        (ServerError::NotAGitRepo, "not_a_git_repo"),
    ] {
        let resp = err.into_response();
        assert_eq!(resp.status(), StatusCode::PRECONDITION_FAILED);
        let bytes = axum::body::to_bytes(resp.into_body(), 4096)
            .await
            .expect("body bytes");
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(body["error"], expected_code);
        assert_eq!(body["code"], expected_code);
        assert!(
            body["message"].as_str().is_some_and(|m| !m.is_empty()),
            "expected non-empty message for {expected_code}"
        );
    }
}
