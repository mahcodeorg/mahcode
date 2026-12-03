//! Tests for [`crate::model_favorites`].

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::model_favorites::{
    MAX_FAVORITES, MAX_MODEL_ID_CHARS, TEST_PATH, load_favorites, normalize_favorites,
    save_favorites, store_favorites,
};
use crate::routes_tests::harness;

fn ids(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn round_trip_writes_pretty_json_array_and_creates_parent() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("nested/mahcode/favorites.json");
    let models = ids(&["anthropic/claude-x", "openai/gpt-y"]);
    save_favorites(&path, &models).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, serde_json::to_string_pretty(&models).unwrap());
    assert_eq!(load_favorites(&path), models);
    // No temp files left behind.
    let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap()).unwrap().collect();
    assert_eq!(entries.len(), 1);
}

#[test]
fn missing_or_corrupt_file_loads_empty() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("favorites.json");
    assert!(load_favorites(&path).is_empty());
    std::fs::write(&path, "{not json").unwrap();
    assert!(load_favorites(&path).is_empty());
    std::fs::write(&path, r#"{"models": ["a/b"]}"#).unwrap();
    assert!(load_favorites(&path).is_empty());
}

#[test]
fn normalize_trims_dedupes_and_keeps_order() {
    let out = normalize_favorites(ids(&[
        " b/two ", "a/one", "", "   ", "b/two", "a/one ", "c/3",
    ]))
    .unwrap();
    assert_eq!(out, ids(&["b/two", "a/one", "c/3"]));
}

#[test]
fn normalize_rejects_overlong_id_and_too_many_entries() {
    let long = "x".repeat(MAX_MODEL_ID_CHARS + 1);
    assert!(normalize_favorites(vec![long]).is_err());
    assert!(normalize_favorites(vec!["x".repeat(MAX_MODEL_ID_CHARS)]).is_ok());

    let many: Vec<String> = (0..=MAX_FAVORITES).map(|i| format!("p/m{i}")).collect();
    assert!(normalize_favorites(many).is_err());
    // Duplicates collapse before the cap is applied.
    let dupes: Vec<String> = (0..MAX_FAVORITES * 2)
        .map(|i| format!("p/m{}", i % 3))
        .collect();
    assert_eq!(normalize_favorites(dupes).unwrap().len(), 3);
}

#[test]
fn store_rejects_invalid_without_writing() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("favorites.json");
    let err = store_favorites(&path, vec!["y".repeat(MAX_MODEL_ID_CHARS + 1)]).unwrap_err();
    assert!(matches!(err, crate::error::ServerError::BadRequest(_)));
    assert!(!path.exists());
}

async fn call(router: &axum::Router, method: Method, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri("/api/models/favorites");
    let body = match body {
        Some(value) => {
            builder = builder.header(CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn favorites_routes_round_trip_and_validate() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config/mahcode/favorites.json");
    *TEST_PATH.lock().unwrap() = Some(path.clone());
    let h = harness().await;

    let (status, body) = call(&h.router, Method::GET, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "models": [] }));

    let (status, body) = call(
        &h.router,
        Method::PUT,
        Some(json!({ "models": [" a/one ", "b/two", "a/one", ""] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "models": ["a/one", "b/two"] }));
    assert_eq!(load_favorites(&path), ids(&["a/one", "b/two"]));

    let (status, body) = call(&h.router, Method::GET, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "models": ["a/one", "b/two"] }));

    let long = "z".repeat(MAX_MODEL_ID_CHARS + 1);
    let (status, _) = call(&h.router, Method::PUT, Some(json!({ "models": [long] }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&h.router, Method::PUT, Some(json!({ "nope": 1 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(load_favorites(&path), ids(&["a/one", "b/two"]));

    *TEST_PATH.lock().unwrap() = None;
}
