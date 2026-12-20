use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::automation_test_support::harness;
use crate::routes::build_unprotected_router;

async fn call(
    router: &axum::Router,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn quota_warmup_settings_roundtrip_and_validation() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);

    let (status, defaults) = call(
        &router,
        Method::GET,
        "/api/antigravity/quota-warmup",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{defaults}");
    assert_eq!(defaults["enabled"], false);
    assert_eq!(defaults["model"], Value::Null);

    // Non-Antigravity models and empty slugs are rejected with structured 400.
    for bad in ["openai/gpt-4o", "antigravity/", "agy"] {
        let (status, err) = call(
            &router,
            Method::PUT,
            "/api/antigravity/quota-warmup",
            Some(json!({ "enabled": true, "model": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {err}");
        assert_eq!(err["error"], "invalid_input", "{bad}: {err}");
        assert!(
            err["message"].as_str().unwrap().contains("Antigravity"),
            "{bad}: {err}"
        );
    }

    // Valid settings persist and roundtrip (trimmed + lowercased prefix).
    let (status, saved) = call(
        &router,
        Method::PUT,
        "/api/antigravity/quota-warmup",
        Some(json!({ "enabled": true, "model": "  ANTIGRAVITY/gemini-4-neon-low  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["enabled"], true);
    assert_eq!(saved["model"], "antigravity/gemini-4-neon-low");

    let (status, loaded) = call(
        &router,
        Method::GET,
        "/api/antigravity/quota-warmup",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded, saved);

    // Blank model means "use the CLI default".
    let (status, cleared) = call(
        &router,
        Method::PUT,
        "/api/antigravity/quota-warmup",
        Some(json!({ "enabled": false, "model": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["enabled"], false);
    assert_eq!(cleared["model"], Value::Null);
}

#[tokio::test]
async fn quota_warmup_rejects_malformed_json() {
    let h = harness();
    let router = build_unprotected_router(h.state.clone(), false);

    let request = Request::builder()
        .method(Method::PUT)
        .uri("/api/antigravity/quota-warmup")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from("{not valid json"))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "invalid_input");
    assert!(body["message"].as_str().unwrap().contains("invalid JSON"));
}
