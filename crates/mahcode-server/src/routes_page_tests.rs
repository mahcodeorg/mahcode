//! What the web page relies on: project folders, the server's system,
//! terminals in worktrees and the reason a run failed.

use axum::http::{Method, StatusCode};
use mahcode_core::{SessionId, SessionStatus};
use serde_json::{Value, json};

use super::{harness, project_dir, request_status, response_json, seed_project, seed_session};

#[tokio::test]
async fn health_names_the_servers_system() {
    let harness = harness().await;
    let body = response_json(&harness.router, Method::GET, "/api/health", None).await;
    assert_eq!(body["os"], std::env::consts::OS);
}

#[tokio::test]
async fn a_project_needs_an_existing_folder_with_a_full_path() {
    let harness = harness().await;
    let post = |path: String| {
        let router = harness.router.clone();
        async move {
            let body = json!({ "path": path, "name": "p" }).to_string();
            response_json(&router, Method::POST, "/api/projects", Some(body)).await
        }
    };
    for (path, why) in [("relative/dir", "not a full path"), ("", "Enter the folder")] {
        let body = post(path.to_string()).await;
        assert!(body.to_string().contains(why), "{path}: {body}");
    }
    let missing = std::path::Path::new(&project_dir("/page/here")).join("missing");
    let body = post(missing.to_string_lossy().into_owned()).await;
    assert!(body.to_string().contains("does not exist"), "{body}");

    let folder = project_dir("/page/quoted folder");
    let body = post(format!("\"{folder}\"")).await;
    assert_eq!(body["path"], folder.as_str());
}

#[tokio::test]
async fn a_terminal_opens_in_a_folder_of_its_project_only() {
    let harness = harness().await;
    let project = seed_project(&harness.router, "/page/term", "t").await;
    let worktree = project_dir("/page/term-worktree");
    let elsewhere = project_dir("/page/elsewhere");
    let session = seed_session(&harness.router, &project, "s").await;
    harness
        .state
        .db
        .update_session_working_dir(&SessionId(session.parse().unwrap()), Some(&worktree))
        .unwrap();

    let url = format!("/api/projects/{project}/terminals");
    let open = |cwd: Value| Some(json!({ "cwd": cwd }).to_string());
    let body = response_json(&harness.router, Method::POST, &url, open(json!(worktree))).await;
    assert_eq!(body["cwd"], worktree.as_str(), "{body}");
    let body = response_json(&harness.router, Method::POST, &url, open(Value::Null)).await;
    assert_eq!(body["cwd"], project_dir("/page/term").as_str(), "{body}");
    let status = request_status(&harness.router, Method::POST, &url, open(json!(elsewhere))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_failed_session_keeps_its_reason_until_it_runs_again() {
    let harness = harness().await;
    let project = seed_project(&harness.router, "/page/failed", "f").await;
    let session = seed_session(&harness.router, &project, "s").await;
    let id = SessionId(session.parse().unwrap());
    let url = format!("/api/sessions/{session}");
    harness
        .state
        .db
        .finish_session_run_with_error(&id, SessionStatus::Faulted, "failed", Some("no such model"))
        .unwrap();
    let body = response_json(&harness.router, Method::GET, &url, None).await;
    assert_eq!(body["last_error"], "no such model");

    harness.state.db.update_session_status(&id, SessionStatus::Running).unwrap();
    let body = response_json(&harness.router, Method::GET, &url, None).await;
    assert!(body.get("last_error").is_none(), "{body}");
}

#[tokio::test]
async fn mcp_create_session_does_not_register_a_missing_folder() {
    let harness = harness().await;
    let data = tempfile::tempdir().unwrap();
    let missing = data.path().join("missing");
    let args = json!({ "directory": missing, "title": "t" });
    let error = crate::mcp_tools::handle_create_session_in(&harness.state, args.as_object().unwrap(), data.path())
        .await
        .unwrap_err();
    assert!(error.1.contains("does not exist"), "{}", error.1);
    assert!(harness.db.list_projects().unwrap().is_empty());
}
