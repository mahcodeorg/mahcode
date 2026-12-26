//! Creating, editing and deleting personal bots over HTTP.

use std::path::Path;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::AppState;
use crate::routes::build_router;
use crate::routes_bots_tests::build_test_state;

pub(crate) fn fixture() -> (AppState, Router, TempDir) {
    let dir = TempDir::new().expect("temp dir");
    let state = build_test_state(dir.path());
    let router = build_router(state.clone());
    (state, router, dir)
}

pub(crate) async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(json) => {
            builder = builder.header("content-type", "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response =
        router.clone().oneshot(builder.body(body).unwrap()).await.expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("read body");
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// Create a personal bot in an existing folder.
pub(crate) async fn personal_bot(router: &Router, folder: &Path, extra: Value) -> Value {
    let mut body = json!({ "name": "Kid", "folder": folder });
    body.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    let (status, bot) = send(router, Method::POST, "/api/personal-bots", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{bot}");
    bot
}

#[tokio::test]
async fn a_personal_bot_gets_a_hidden_project_and_default_switches() {
    let (state, router, dir) = fixture();
    let bot = personal_bot(&router, dir.path(), json!({})).await;
    assert_eq!(bot["kind"], "personal");
    assert_eq!(bot["folder_created"], false);
    assert_eq!(bot["folder"], json!(dir.path().canonicalize().unwrap()));
    for (key, on) in [
        ("files", true),
        ("web", true),
        ("schedules", true),
        ("memory", true),
        ("files_elsewhere", false),
        ("commands", false),
        ("browser", false),
        ("mahcode", false),
        ("mcp", false),
    ] {
        assert_eq!(bot["permissions"][key], on, "{key}");
    }
    let (_, projects) = send(&router, Method::GET, "/api/projects", None).await;
    assert_eq!(projects, json!([]));
    assert!(state.db.list_projects().unwrap().is_empty());

    let project = bot["project_id"].as_str().unwrap();
    let (status, _) = send(&router, Method::DELETE, &format!("/api/projects/{project}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &router,
        Method::POST,
        &format!("/api/projects/{project}/bots"),
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_folder_that_is_already_a_project_is_refused() {
    let (_state, router, dir) = fixture();
    personal_bot(&router, dir.path(), json!({})).await;
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/personal-bots",
        Some(json!({ "name": "Other", "folder": dir.path() })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

#[tokio::test]
async fn switches_are_edited_and_telegram_is_refused() {
    let (_state, router, dir) = fixture();
    let bot = personal_bot(&router, dir.path(), json!({})).await;
    let uri = format!("/api/bots/{}", bot["id"].as_str().unwrap());
    // Files elsewhere without files is dropped; missing fields read as off.
    let (status, updated) = send(
        &router,
        Method::PATCH,
        &uri,
        Some(json!({ "permissions": { "files_elsewhere": true, "commands": true } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["permissions"]["commands"], true);
    assert_eq!(updated["permissions"]["files_elsewhere"], false);
    assert_eq!(updated["permissions"]["web"], false);
    let (status, _) =
        send(&router, Method::PATCH, &uri, Some(json!({ "telegram_enabled": true }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn deleting_keeps_a_folder_mahcode_did_not_make() {
    let (state, router, dir) = fixture();
    let folder = dir.path().join("mine");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("note.txt"), "keep").unwrap();
    let bot = personal_bot(&router, &folder, json!({})).await;
    let uri = format!("/api/bots/{}?delete_folder=true", bot["id"].as_str().unwrap());
    let (status, body) = send(&router, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["folder_deleted"], false);
    assert!(folder.join("note.txt").exists());
    let project = bot["project_id"].as_str().unwrap();
    assert!(state.db.get_project_by_id(project).unwrap().is_none());
}

#[tokio::test]
async fn the_switch_list_carries_engine_notes() {
    let (_state, router, _dir) = fixture();
    let (_, plain) = send(&router, Method::GET, "/api/bot-permissions", None).await;
    assert_eq!(plain.as_array().unwrap().len(), 9);
    assert!(plain.as_array().unwrap().iter().all(|p| p["note"].is_null()));
    let (_, codex) =
        send(&router, Method::GET, "/api/bot-permissions?model=codex/default", None).await;
    assert!(codex.as_array().unwrap().iter().any(|p| p["key"] == "commands" && p["note"].is_string()));
}
