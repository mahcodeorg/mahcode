use mahcode_core::{Session, SessionId, SessionStatus};

use super::db::PushRegistration;
use super::delivery::deliver;
use super::test_support::*;
use crate::automation_test_support::{PROJECT, harness};
use crate::push_types::{PushEnvironment, PushKind, PushPlatform, PushStatus};
use crate::relay::push::PushGateway;

#[tokio::test]
async fn the_title_is_per_device_and_a_working_environment_is_stored() {
    let bad = fake_http2(always(
        400,
        serde_json::json!({ "reason": "BadDeviceToken" }),
    ))
    .await;
    let good = fake_http2(always(200, serde_json::Value::Null)).await;
    let gateway = PushGateway::new(Some(apns_client(&bad, &good)), None, "dev.mahcode.app");
    let relay = relay(gateway).await;
    let harness = harness();
    relay.connect(&harness.state, harness.dir.path());

    let id = SessionId::new();
    let now = chrono::Utc::now();
    harness
        .state
        .db
        .insert_session(&Session {
            id,
            project_id: PROJECT.into(),
            parent_session_id: None,
            agent: "Code".into(),
            title: Some("Secret plan".into()),
            status: SessionStatus::Idle,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    for (token, include_title) in [(APNS_TOKEN.to_string(), false), ("c".repeat(64), true)] {
        harness
            .state
            .db
            .register_push_device(PushRegistration {
                platform: PushPlatform::Apns,
                token: &token,
                app_id: "dev.mahcode.app",
                environment: PushEnvironment::Production,
                device_name: None,
                include_title: Some(include_title),
                kinds: None,
                relay_device_id: None,
            })
            .unwrap();
    }
    let devices = harness.state.db.push_devices().unwrap();
    let results = deliver(&harness.state, PushKind::TurnFailed, Some(id), &devices)
        .await
        .unwrap();
    assert!(results.iter().all(|r| r.status == PushStatus::Sent));

    for request in good.requests() {
        let alert = &request.json()["aps"]["alert"];
        let expected = if request.path.ends_with(APNS_TOKEN) {
            "mahcode"
        } else {
            "Secret plan"
        };
        assert_eq!(alert["title"], serde_json::json!(expected));
        assert_eq!(
            alert["body"],
            serde_json::json!("A session stopped with an error.")
        );
    }
    let stored = harness.state.db.push_devices().unwrap();
    assert!(
        stored
            .iter()
            .all(|d| d.environment == PushEnvironment::Sandbox)
    );
}

#[tokio::test]
async fn a_title_stays_plain_when_privacy_cannot_be_read() {
    let apns = fake_http2(always(200, serde_json::Value::Null)).await;
    let gateway = PushGateway::new(Some(apns_client(&apns, &apns)), None, "dev.mahcode.app");
    let relay = relay(gateway).await;
    let harness = harness();
    relay.connect(&harness.state, harness.dir.path());
    let id = SessionId::new();
    let now = chrono::Utc::now();
    let db = &harness.state.db;
    db.insert_session(&Session {
        id,
        project_id: PROJECT.into(),
        parent_session_id: None,
        agent: "Code".into(),
        title: Some("Secret plan".into()),
        status: SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    })
    .unwrap();
    db.register_push_device(PushRegistration {
        platform: PushPlatform::Apns,
        token: APNS_TOKEN,
        app_id: "dev.mahcode.app",
        environment: PushEnvironment::Production,
        device_name: None,
        include_title: Some(true),
        kinds: None,
        relay_device_id: None,
    })
    .unwrap();
    db.lock()
        .execute_batch("ALTER TABLE bot_privacy RENAME TO bot_privacy_gone")
        .unwrap();
    let devices = db.push_devices().unwrap();
    deliver(&harness.state, PushKind::TurnFinished, Some(id), &devices)
        .await
        .unwrap();
    assert_eq!(
        apns.requests()[0].json()["aps"]["alert"]["title"],
        "mahcode"
    );
}
