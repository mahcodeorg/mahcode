//! `/v1/push`: what reaches APNs and FCM, and what a machine may not do.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::Version;
use serde_json::{Value, json};

use super::super::push_limits::{MAX_SENDS_PER_MINUTE, MAX_TOKENS_PER_DAY, PushLimiter};
use super::PushGateway;
use crate::push::test_support::*;
use crate::relay::push_fcm::{FcmClient, FcmConfig};

const APPS: &str = "dev.mahcode.app";
const SESSION: &str = "11111111-2222-3333-4444-555555555555";

fn device(platform: &str, token: &str, environment: &str) -> Value {
    json!({
        "id": "d1", "platform": platform, "token": token, "app_id": "dev.mahcode.app",
        "environment": environment, "title": "mahcode",
    })
}

fn request(devices: Vec<Value>) -> Value {
    json!({ "kind": "needs_input", "session_id": SESSION, "devices": devices })
}

async fn post(relay: &TestRelay, body: &Value) -> (u16, Value) {
    let response = reqwest::Client::new()
        .post(format!("{}/v1/push", relay.url))
        .bearer_auth(relay.credential())
        .json(body)
        .send()
        .await
        .unwrap();
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

#[tokio::test]
async fn apns_is_spoken_over_http2_with_the_contract_fields() {
    let apns = fake_http2(always(200, Value::Null)).await;
    let gateway = PushGateway::new(Some(apns_client(&apns, &apns)), None, APPS);
    let relay = relay(gateway).await;

    let (status, body) = post(
        &relay,
        &request(vec![device("apns", APNS_TOKEN, "production")]),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["results"][0], json!({ "id": "d1", "status": "sent" }));

    let sent = &apns.requests()[0];
    assert_eq!(sent.version, Version::HTTP_2);
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.path, format!("/3/device/{APNS_TOKEN}"));
    assert!(sent.header("authorization").starts_with("Bearer ey"));
    assert_eq!(sent.header("apns-topic"), "dev.mahcode.app");
    assert_eq!(sent.header("apns-push-type"), "alert");
    assert_eq!(
        sent.header("apns-collapse-id"),
        format!("{SESSION}-needs_input")
    );
    let expiration: i64 = sent.header("apns-expiration").parse().unwrap();
    let in_secs = expiration - crate::relay_proto::ids::unix_now();
    assert!((86_300..=86_400).contains(&in_secs));
    assert_eq!(
        sent.json(),
        json!({
            "aps": {
                "alert": { "title": "mahcode", "body": "A session has a question for you." },
                "sound": "default", "thread-id": SESSION,
            },
            "session_id": SESSION, "kind": "needs_input", "machine_id": relay.machine_id,
        })
    );
}

#[tokio::test]
async fn fcm_message_follows_the_contract() {
    let fcm = fake_fcm(200, json!({})).await;
    let relay = relay(PushGateway::new(None, Some(fcm_client(&fcm)), APPS)).await;
    let (status, body) = post(
        &relay,
        &request(vec![device("fcm", FCM_TOKEN, "production")]),
    )
    .await;
    assert_eq!(
        (status, &body["results"][0]["status"]),
        (200, &json!("sent"))
    );

    let requests = fcm.requests();
    assert_eq!(requests[0].path, "/token");
    assert!(requests[0].body.contains("assertion=ey"));
    assert_eq!(requests[1].path, "/v1/projects/test-project/messages:send");
    assert_eq!(requests[1].header("authorization"), "Bearer access");
    let message = &requests[1].json()["message"];
    assert_eq!(message["token"], json!(FCM_TOKEN));
    assert_eq!(
        message["data"],
        json!({ "session_id": SESSION, "kind": "needs_input", "machine_id": relay.machine_id })
    );
    assert_eq!(message["android"]["priority"], json!("high"));
    assert_eq!(message["android"]["ttl"], json!("86400s"));
    assert_eq!(
        message["android"]["notification"],
        json!({ "channel_id": "sessions", "tag": format!("{SESSION}-needs_input") })
    );
}

async fn apns_outcome(production: (u16, &str), sandbox: (u16, &str)) -> (Value, usize, usize) {
    let body = |reason: &str| json!({ "reason": reason });
    let prod = fake_http2(always(production.0, body(production.1))).await;
    let sand = fake_http2(always(sandbox.0, body(sandbox.1))).await;
    let relay = relay(PushGateway::new(
        Some(apns_client(&prod, &sand)),
        None,
        APPS,
    ))
    .await;
    let (_, reply) = post(
        &relay,
        &request(vec![device("apns", APNS_TOKEN, "production")]),
    )
    .await;
    (
        reply["results"][0].clone(),
        prod.requests().len(),
        sand.requests().len(),
    )
}

#[tokio::test]
async fn a_bad_token_is_tried_in_the_other_environment_first() {
    let (result, prod, sand) = apns_outcome((400, "BadDeviceToken"), (200, "")).await;
    assert_eq!(
        result,
        json!({ "id": "d1", "status": "sent", "environment": "sandbox" })
    );
    assert_eq!((prod, sand), (1, 1));

    let (result, ..) = apns_outcome((400, "BadDeviceToken"), (400, "BadDeviceToken")).await;
    assert_eq!(result["status"], json!("invalid_token"));
    let (result, prod, sand) = apns_outcome((410, "Unregistered"), (200, "")).await;
    assert_eq!(result["status"], json!("invalid_token"));
    assert_eq!((prod, sand), (1, 0));
}

#[tokio::test]
async fn a_fault_of_our_key_never_condemns_a_token() {
    for production in [
        (403, "InvalidProviderToken"),
        (403, "ExpiredProviderToken"),
        (400, "DeviceTokenNotForTopic"),
        (500, "InternalServerError"),
    ] {
        let (result, ..) = apns_outcome(production, (200, "")).await;
        assert_eq!(result["status"], json!("failed"), "{}", production.1);
    }
    // The other environment refusing our key is not the token's fault either.
    let (result, ..) =
        apns_outcome((400, "BadDeviceToken"), (403, "BadEnvironmentKeyInToken")).await;
    assert_eq!(result["status"], json!("failed"));
}

#[tokio::test]
async fn only_unregistered_condemns_an_fcm_token() {
    for (status, error, expected) in [
        (
            404,
            json!({ "status": "NOT_FOUND", "details": [{ "errorCode": "UNREGISTERED" }] }),
            "invalid_token",
        ),
        (404, json!({ "status": "NOT_FOUND" }), "failed"),
        (403, json!({ "status": "PERMISSION_DENIED" }), "failed"),
    ] {
        let fcm = fake_fcm(status, json!({ "error": error })).await;
        let relay = relay(PushGateway::new(None, Some(fcm_client(&fcm)), APPS)).await;
        let (_, reply) = post(
            &relay,
            &request(vec![device("fcm", FCM_TOKEN, "production")]),
        )
        .await;
        assert_eq!(reply["results"][0]["status"], json!(expected), "{status}");
    }
}

#[tokio::test]
async fn what_a_machine_may_not_send() {
    let apns = fake_http2(always(200, Value::Null)).await;
    let relay = relay(PushGateway::new(
        Some(apns_client(&apns, &apns)),
        None,
        APPS,
    ))
    .await;
    let good = device("apns", APNS_TOKEN, "production");
    let with = |key: &str, value: Value| {
        let mut changed = good.clone();
        changed[key] = value;
        changed
    };

    for (body, why) in [
        (request(vec![]), "no device"),
        (request(vec![good.clone(); 17]), "too many devices"),
        (
            request(vec![with("title", json!("x".repeat(81)))]),
            "long title",
        ),
        (request(vec![with("body", json!("free text"))]), "body"),
        (
            json!({ "kind": "needs_input", "session_id": "a".repeat(49), "devices": [good] }),
            "long session id",
        ),
        (
            json!({ "kind": "needs_input", "session_id": SESSION, "devices": [good], "body": "x" }),
            "unknown field",
        ),
    ] {
        assert_eq!(post(&relay, &body).await.0, 400, "{why}");
    }
    let huge = request(vec![with("token", json!("a".repeat(100_000)))]);
    assert_eq!(post(&relay, &huge).await.0, 413);

    for (changed, reason) in [
        (
            with("app_id", json!("com.example.other")),
            "app_id_not_allowed",
        ),
        (
            with("token", json!(format!("../{APNS_TOKEN}"))),
            "bad_token_format",
        ),
    ] {
        let (_, reply) = post(&relay, &request(vec![changed])).await;
        assert_eq!(reply["results"][0]["reason"], json!(reason));
        assert_eq!(reply["results"][0]["status"], json!("failed"));
    }
    assert!(apns.requests().is_empty());

    let anonymous = reqwest::Client::new()
        .post(format!("{}/v1/push", relay.url))
        .bearer_auth(format!("{}.wrong", relay.machine_id))
        .json(&request(vec![good.clone()]))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status().as_u16(), 401);
}

#[tokio::test]
async fn capabilities_and_a_relay_without_keys() {
    let relay = relay(PushGateway::new(None, None, APPS)).await;
    let capabilities: Value = reqwest::Client::new()
        .get(format!("{}/v1/push", relay.url))
        .bearer_auth(relay.credential())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(capabilities, json!({ "apns": false, "fcm": false }));
    let (status, body) = post(
        &relay,
        &request(vec![device("apns", APNS_TOKEN, "sandbox")]),
    )
    .await;
    assert_eq!(
        (status, &body["error"]),
        (503, &json!("push_not_configured"))
    );
}

#[tokio::test]
async fn one_platform_without_keys_is_unconfigured_and_the_rate_is_limited() {
    let fcm = fake_fcm(200, json!({})).await;
    let relay = relay(PushGateway::new(None, Some(fcm_client(&fcm)), APPS)).await;
    let apns_only = request(vec![device("apns", APNS_TOKEN, "sandbox")]);
    let (_, body) = post(&relay, &apns_only).await;
    assert_eq!(body["results"][0]["status"], json!("unconfigured"));
    for _ in 1..MAX_SENDS_PER_MINUTE {
        assert_eq!(post(&relay, &apns_only).await.0, 200);
    }
    assert_eq!(post(&relay, &apns_only).await.0, 429);
    drop(relay.state);
}

#[test]
fn a_machine_can_reach_only_a_few_tokens_a_day() {
    let limiter = PushLimiter::default();
    let start = Instant::now();
    for index in 0..MAX_TOKENS_PER_DAY {
        let now = start + Duration::from_secs(index as u64 * 2);
        limiter.admit("m", &[index.to_string()], now).unwrap();
    }
    let later = start + Duration::from_secs(3600);
    assert!(limiter.admit("m", &["one more".into()], later).is_err());
    assert!(limiter.admit("m", &["0".into()], later).is_ok());
    assert!(limiter.admit("other", &["one more".into()], later).is_ok());
    let next_day = start + Duration::from_secs(25 * 3600);
    assert!(limiter.admit("m", &["one more".into()], next_day).is_ok());
}

#[tokio::test]
async fn only_a_test_is_about_no_session() {
    let fcm = fake_fcm(200, json!({})).await;
    let relay = relay(PushGateway::new(None, Some(fcm_client(&fcm)), APPS)).await;
    let about = |kind: &str| {
        json!({
            "kind": kind, "session_id": "",
            "devices": [device("fcm", FCM_TOKEN, "production")],
        })
    };
    assert_eq!(post(&relay, &about("turn_finished")).await.0, 400);
    assert_eq!(post(&relay, &about("test")).await.0, 200);
    let message = &fcm.requests()[1].json()["message"];
    assert_eq!(message["data"]["session_id"], json!(""));
    assert_eq!(message["android"]["notification"]["tag"], json!("test"));
}

#[tokio::test]
async fn a_device_id_is_an_id_and_a_title_has_no_control_characters() {
    let fcm = fake_fcm(200, json!({})).await;
    let relay = relay(PushGateway::new(None, Some(fcm_client(&fcm)), APPS)).await;
    let mut forged = device("fcm", FCM_TOKEN, "production");
    forged["id"] = json!("d1\nforged log line");
    assert_eq!(post(&relay, &request(vec![forged])).await.0, 400);

    let mut titled = device("fcm", FCM_TOKEN, "production");
    titled["title"] = json!("a\r\nb\u{1b}[2J");
    assert_eq!(post(&relay, &request(vec![titled])).await.0, 200);
    let message = &fcm.requests()[1].json()["message"];
    assert_eq!(message["notification"]["title"], json!("ab[2J"));
}

#[tokio::test]
async fn a_hanging_token_endpoint_is_waited_for_once() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            held.push(socket);
        }
    });
    let config = FcmConfig {
        project_id: "test-project".into(),
        client_email: "push@test-project.invalid".into(),
        private_key: rsa_key_pem(),
        token_uri: format!("{url}/token"),
        base_url: url,
    };
    let fcm = FcmClient::with_timeout(config, Duration::from_millis(300)).unwrap();
    let relay = relay(PushGateway::new(None, Some(Arc::new(fcm)), APPS)).await;
    let devices = vec![device("fcm", FCM_TOKEN, "production"); 16];
    let started = Instant::now();
    let (_, reply) = post(&relay, &request(devices)).await;
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let results = reply["results"].as_array().unwrap();
    assert!(
        results
            .iter()
            .all(|r| r["reason"] == json!("oauth_unreachable"))
    );
}
