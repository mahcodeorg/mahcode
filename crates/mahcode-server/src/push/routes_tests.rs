use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, header::CONTENT_TYPE};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::test_support::*;
use crate::automation_test_support::{Harness, harness};
use crate::relay::push::PushGateway;

async fn call(router: &Router, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn router(harness: &Harness) -> Router {
    crate::routes::build_unprotected_router(harness.state.clone(), false)
}

fn apns_body() -> Value {
    json!({
        "platform": "apns", "token": APNS_TOKEN, "app_id": "dev.mahcode.app",
        "environment": "production", "device_name": "iPhone",
    })
}

#[tokio::test]
async fn register_change_and_remove() {
    let harness = harness();
    let router = router(&harness);
    let (status, device) = call(
        &router,
        Method::POST,
        "/api/push/devices",
        Some(apns_body()),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(device["include_title"], json!(false));
    assert_eq!(
        device["kinds"],
        json!(["turn_finished", "needs_input", "permission"])
    );
    assert_eq!(device["token_suffix"], json!("7e8f90"));
    assert!(!device.to_string().contains(APNS_TOKEN));

    let path = format!("/api/push/devices/{}", device["id"].as_str().unwrap());
    let change = json!({ "include_title": true, "kinds": ["needs_input"] });
    let (_, changed) = call(&router, Method::PATCH, &path, Some(change)).await;
    assert_eq!(changed["include_title"], json!(true));
    assert_eq!(changed["kinds"], json!(["needs_input"]));

    assert_eq!(call(&router, Method::DELETE, &path, None).await.0, 204);
    assert_eq!(call(&router, Method::DELETE, &path, None).await.0, 404);
    assert_eq!(
        call(&router, Method::PATCH, &path, Some(json!({}))).await.0,
        404
    );
}

#[tokio::test]
async fn bad_registrations_are_refused() {
    let harness = harness();
    let router = router(&harness);
    for (key, value) in [
        ("token", json!("not hex, not long")),
        ("app_id", json!("a b")),
        ("kinds", json!(["turn_failed"])),
        ("platform", json!("webpush")),
    ] {
        let mut body = apns_body();
        body[key] = value;
        let (status, _) = call(&router, Method::POST, "/api/push/devices", Some(body)).await;
        assert!((400..500).contains(&status), "{key}");
    }
    assert!(harness.state.db.push_devices().unwrap().is_empty());
}

async fn overview(router: &Router) -> (Value, Value) {
    let (status, body) = call(router, Method::GET, "/api/push", None).await;
    assert_eq!(status, 200);
    (body["available"].clone(), body["reason"].clone())
}

#[tokio::test]
async fn reason_without_a_relay_and_with_one_without_keys() {
    let harness = harness();
    let router = router(&harness);
    assert_eq!(overview(&router).await, (json!(false), json!("no_relay")));
    let (_, device) = call(
        &router,
        Method::POST,
        "/api/push/devices",
        Some(apns_body()),
    )
    .await;
    let test = format!("/api/push/devices/{}/test", device["id"].as_str().unwrap());
    let (_, result) = call(&router, Method::POST, &test, None).await;
    assert_eq!(
        result,
        json!({ "status": "unconfigured", "reason": "no_relay" })
    );

    let relay = relay(PushGateway::new(None, None, "dev.mahcode.app")).await;
    relay.connect(&harness.state, harness.dir.path());
    assert_eq!(
        overview(&router).await,
        (json!(false), json!("relay_not_configured"))
    );
}

#[tokio::test]
async fn an_older_relay_is_asked_once() {
    let old = fake(always(404, Value::Null)).await;
    let harness = harness();
    connect_daemon(&harness.state, harness.dir.path(), &old.url, "m");
    let router = router(&harness);
    for _ in 0..3 {
        assert_eq!(
            overview(&router).await,
            (json!(false), json!("relay_not_configured"))
        );
    }
    assert_eq!(old.requests().len(), 1);
}

#[tokio::test]
async fn test_push_reaches_the_service_and_a_dead_token_is_dropped() {
    let apns = fake_http2(always(410, json!({ "reason": "Unregistered" }))).await;
    let gateway = PushGateway::new(Some(apns_client(&apns, &apns)), None, "dev.mahcode.app");
    let relay = relay(gateway).await;
    let harness = harness();
    relay.connect(&harness.state, harness.dir.path());
    let router = router(&harness);
    assert_eq!(overview(&router).await, (json!(true), Value::Null));

    let (_, device) = call(
        &router,
        Method::POST,
        "/api/push/devices",
        Some(apns_body()),
    )
    .await;
    let test = format!("/api/push/devices/{}/test", device["id"].as_str().unwrap());
    let (_, result) = call(&router, Method::POST, &test, None).await;
    assert_eq!(
        result,
        json!({ "status": "invalid_token", "reason": "Unregistered" })
    );
    // A test is about no session: the app only opens.
    let sent = &apns.requests()[0];
    assert_eq!(sent.json()["session_id"], json!(""));
    assert_eq!(sent.json()["kind"], json!("test"));
    assert_eq!(sent.header("apns-collapse-id"), "test");
    assert!(sent.json()["aps"].get("thread-id").is_none());
    assert!(harness.state.db.push_devices().unwrap().is_empty());
}

#[tokio::test]
async fn the_overview_names_the_machine_at_the_relay() {
    let harness = harness();
    let router = router(&harness);
    let (_, body) = call(&router, Method::GET, "/api/push", None).await;
    assert_eq!(body.get("machine_id"), Some(&Value::Null));

    let relay = relay(PushGateway::new(None, None, "dev.mahcode.app")).await;
    relay.connect(&harness.state, harness.dir.path());
    let (_, body) = call(&router, Method::GET, "/api/push", None).await;
    assert_eq!(body["machine_id"], json!(relay.machine_id));
}
