//! Unit tests for bot-targeted automations (auto-ping schedules).

use std::time::Duration as StdDuration;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use chrono::Utc;
use mahcode_core::{Role, Session};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::automation_runner::{run_now, tick};
use crate::automation_test_support::{PROJECT, harness};
use crate::automations::{create, parse_patch};
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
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

fn insert_bot(state: &crate::AppState, project_id: &str, name: &str) -> BotRecord {
    let mut session = Session::new("Code", project_id, None);
    session.title = Some(name.to_string());
    state.db.insert_session(&session).unwrap();
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: project_id.into(),
        session_id: session.id,
        name: name.into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Stay concise.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

#[tokio::test]
async fn target_bot_id_persists_validates_and_filters_over_http() {
    let h = harness();
    let other_dir = tempfile::TempDir::new().unwrap();
    h.state
        .db
        .insert_project(&crate::ProjectRecord {
            id: "other-project".into(),
            path: other_dir.path().to_string_lossy().into_owned(),
            name: "other".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let bot = insert_bot(&h.state, PROJECT, "Release Bot");
    let other_bot = insert_bot(&h.state, "other-project", "Other Bot");
    let router = build_unprotected_router(h.state.clone(), false);

    // Omitting project_id defaults to the bot's project.
    let (status, created) = call(
        &router,
        Method::POST,
        "/api/automations",
        Some(json!({
            "name": "Hourly check",
            "prompt": "Check CI status",
            "schedule": { "type": "interval", "every_seconds": 3600 },
            "target_bot_id": bot.id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["project_id"], PROJECT);
    assert_eq!(created["target_bot_id"], bot.id);
    let auto_id = created["id"].as_str().unwrap().to_string();

    // Non-bot automation in the same project.
    let (status, regular) = call(
        &router,
        Method::POST,
        "/api/automations",
        Some(json!({
            "name": "Regular",
            "project_id": PROJECT,
            "prompt": "Run task",
            "schedule": { "type": "interval", "every_seconds": 3600 },
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{regular}");
    assert_eq!(regular["target_bot_id"], Value::Null);

    // GET /api/automations?target_bot_id=... returns only matching bot schedules.
    let (status, filtered) = call(
        &router,
        Method::GET,
        &format!("/api/automations?target_bot_id={}", bot.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = filtered["automations"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], auto_id);

    // Unknown bot id rejected.
    let (status, err) = call(
        &router,
        Method::POST,
        "/api/automations",
        Some(json!({
            "name": "Bad bot",
            "project_id": PROJECT,
            "prompt": "Ping",
            "schedule": { "type": "interval", "every_seconds": 3600 },
            "target_bot_id": "missing-bot",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");

    // Mismatched project_id vs bot.project_id rejected.
    let (status, err) = call(
        &router,
        Method::POST,
        "/api/automations",
        Some(json!({
            "name": "Wrong project",
            "project_id": PROJECT,
            "prompt": "Ping",
            "schedule": { "type": "interval", "every_seconds": 3600 },
            "target_bot_id": other_bot.id,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");

    // PATCH can clear target_bot_id with null.
    let (status, patched) = call(
        &router,
        Method::PATCH,
        &format!("/api/automations/{auto_id}"),
        Some(json!({ "target_bot_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["target_bot_id"], Value::Null);
    assert!(
        h.state
            .db
            .list_automations_for_bot(&bot.id)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn bot_targeted_automation_delivers_ping_into_existing_bot_session() {
    let h = harness();
    let bot = insert_bot(&h.state, PROJECT, "Ops Bot");
    let sessions_before = h.state.db.list_sessions(Some(PROJECT)).unwrap().len();

    let map = json!({
        "name": "Daily standup",
        "prompt": "Report blockers",
        "schedule": { "type": "interval", "every_seconds": 3600 },
        "target_bot_id": bot.id,
    });
    let record = create(
        &h.state,
        parse_patch(map.as_object().unwrap(), true, &[]).unwrap(),
        Utc::now(),
    )
    .unwrap();

    let run = run_now(&h.state, &record.id, Utc::now()).unwrap();
    assert_eq!(
        run.session_id.as_deref(),
        Some(bot.session_id.to_string().as_str())
    );

    // Wait for the spawned ping delivery and watcher completion.
    let mut finished = None;
    for _ in 0..200 {
        let current = h.state.db.get_automation_run(&run.id).unwrap().unwrap();
        if current.status != "running" {
            finished = Some(current);
            break;
        }
        tokio::time::sleep(StdDuration::from_millis(25)).await;
    }
    assert!(finished.is_some(), "bot ping run should finish");

    // Must not spawn a new session.
    let sessions_after = h.state.db.list_sessions(Some(PROJECT)).unwrap().len();
    assert_eq!(sessions_after, sessions_before);

    // Ping message must land in the bot's existing session with the expected prefix.
    let messages = h.state.db.list_messages(&bot.session_id).unwrap();
    assert!(messages.iter().any(|m| {
        m.role == Role::User
            && m.content == "[Scheduled ping — \"Daily standup\"]\nReport blockers"
    }));
}

#[tokio::test]
async fn bot_targeted_automation_with_deleted_bot_records_failed_run() {
    let h = harness();
    let bot = insert_bot(&h.state, PROJECT, "Temp Bot");
    let map = json!({
        "name": "Ping",
        "prompt": "Hello",
        "schedule": { "type": "interval", "every_seconds": 3600 },
        "target_bot_id": bot.id,
    });
    let record = create(
        &h.state,
        parse_patch(map.as_object().unwrap(), true, &[]).unwrap(),
        Utc::now(),
    )
    .unwrap();
    h.state.db.delete_bot(&bot.id).unwrap();
    h.state
        .db
        .set_automation_next_run(&record.id, Some(Utc::now() - chrono::Duration::seconds(5)), true)
        .unwrap();

    tick(&h.state, Utc::now());
    let runs = h.state.db.list_automation_runs(&record.id, 10).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, "failed");
    assert!(
        runs[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("target bot not found")
    );
}
