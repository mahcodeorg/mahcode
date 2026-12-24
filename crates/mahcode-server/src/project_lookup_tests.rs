//! Projects are found by directory, whichever way its path is spelled.

#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use chrono::{DateTime, Utc};
use mahcode_core::tool::ToolContext;
use mahcode_core::{MessageId, Session};
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::automation_test_support::{Harness, harness};
use crate::mcp_tools::handle_create_session;
use crate::{AppState, ProjectRecord};

const LINKED: &str = "linked-project";

/// A real directory and a symlink to it, independent of `$TMPDIR`.
struct Dirs {
    root: TempDir,
    real: PathBuf,
    link: PathBuf,
}

fn dirs() -> Dirs {
    let root = TempDir::new().unwrap();
    let base = root.path().canonicalize().unwrap();
    let (real, link) = (base.join("real"), base.join("link"));
    std::fs::create_dir(&real).unwrap();
    symlink(&real, &link).unwrap();
    Dirs { root, real, link }
}

fn insert(state: &AppState, id: &str, path: &Path, created_at: DateTime<Utc>) {
    let project = ProjectRecord {
        id: id.into(),
        path: path.to_string_lossy().into_owned(),
        name: id.into(),
        created_at,
    };
    state.db.insert_project(&project).unwrap();
}

async fn mcp_project(state: &AppState, directory: &Path) -> Value {
    let args: Map<String, Value> = Map::from_iter([("directory".into(), json!(directory))]);
    handle_create_session(state, &args).await.unwrap()["project_id"].clone()
}

fn router(h: &Harness) -> Router {
    let mut state = h.state.clone();
    let model = crate::routes::ConfiguredModel { name: None, context_window_tokens: None, vision: None };
    state.models = std::collections::BTreeMap::from([("openai/test-model".into(), model)]);
    state.default_model = Some("openai/test-model".into());
    crate::routes::build_router_with_api_security(state, Some("token".into()), false)
}

async fn post(router: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer token")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn api_project(router: &Router, directory: &Path) -> Value {
    let (status, report) = post(router, "/api/v1/sessions", json!({"directory": directory})).await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    report["session"]["project_id"].clone()
}

#[tokio::test]
async fn native_create_session_without_directory_reuses_a_symlinked_project() {
    let (h, d) = (harness(), dirs());
    insert(&h.state, LINKED, &d.link, Utc::now());
    let caller = Session::new("Code", LINKED, None);
    h.state.db.insert_session(&caller).unwrap();
    let ctx = ToolContext::new(caller.id, MessageId::new(), d.link.clone());
    let tool = crate::native_mcp::tools(&h.state)
        .into_iter()
        .find(|t| t.name().ends_with("__create_session"))
        .unwrap();
    let result = tool.execute(&ctx, "c1", json!({})).await.unwrap();
    assert!(!result.is_error, "{}", result.output);
    let created: Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(created["project_id"], LINKED);
}

#[tokio::test]
async fn mcp_create_session_reuses_a_symlinked_project_by_either_path() {
    let (h, d) = (harness(), dirs());
    insert(&h.state, LINKED, &d.link, Utc::now());
    assert_eq!(mcp_project(&h.state, &d.link).await, LINKED);
    assert_eq!(mcp_project(&h.state, &d.real).await, LINKED);
}

#[tokio::test]
async fn sessions_api_reuses_a_symlinked_project_by_either_path() {
    let (h, d) = (harness(), dirs());
    insert(&h.state, LINKED, &d.link, Utc::now());
    let router = router(&h);
    assert_eq!(api_project(&router, &d.link).await, LINKED);
    assert_eq!(api_project(&router, &d.real).await, LINKED);
}

#[tokio::test]
async fn the_oldest_of_several_matching_projects_wins() {
    let (h, d) = (harness(), dirs());
    let other = d.real.with_file_name("other-link");
    symlink(&d.real, &other).unwrap();
    let older = Utc::now() - chrono::Duration::hours(1);
    insert(&h.state, "newer", &d.link, Utc::now());
    insert(&h.state, "older", &other, older);
    assert_eq!(mcp_project(&h.state, &d.real).await, "older");
}

#[tokio::test]
async fn a_missing_stored_path_does_not_break_lookup() {
    let (h, d) = (harness(), dirs());
    let gone = d.root.path().join("gone");
    insert(&h.state, "gone", &gone, Utc::now() - chrono::Duration::hours(1));
    insert(&h.state, LINKED, &d.link, Utc::now());
    assert_eq!(mcp_project(&h.state, &d.real).await, LINKED);
}
