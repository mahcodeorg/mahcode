//! The queue as the server uses it: the setting, and moving a job up when
//! someone starts waiting for it.

use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_agent::utility::UtilityEvent;
use mahcode_agent::utility_queue::{Permit, Urgency};
use mahcode_core::{SessionId, SystemEvent};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::bot_compactor::{compact_bot_session, hurry, is_compacting, sweep_idle_bot_compactions};
use crate::bot_context_test_support::{Fixture, finished, fixture, wait_for};
use crate::bot_context_update::try_spawn_update;
use crate::combine_state::{ActiveCombine, register_combine_locks, release_combine_locks};
use crate::db_bots::BotPatch;
use crate::routes::build_router;
use crate::utility_model::{CombineCall, apply_saved_concurrency, queue};

async fn setting(fx: &Fixture, method: Method, body: Option<Value>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri("/api/utility/concurrency")
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = build_router(fx.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn the_limit_is_validated_saved_and_applied_at_once() {
    let fx = fixture();
    let (_, body) = setting(&fx, Method::GET, None).await;
    assert_eq!(body, json!({ "limit": 3 }));

    let (status, _) = setting(&fx, Method::PUT, Some(json!({ "limit": 7 }))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(queue(&fx.state).limit(), 7);
    for bad in [0, 33] {
        let (status, _) = setting(&fx, Method::PUT, Some(json!({ "limit": bad }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (_, body) = setting(&fx, Method::GET, None).await;
    assert_eq!(body, json!({ "limit": 7 }));

    // What a restart does.
    queue(&fx.state).set_limit(1);
    apply_saved_concurrency(&fx.state);
    assert_eq!(queue(&fx.state).limit(), 7);
}

fn with_facts(fx: &Fixture) -> crate::db_bots::BotRecord {
    let bot = fx.bot("b1", true);
    fx.turn(
        &bot,
        "FACT: key_facts | Deploy from branch release/7",
        "noted",
    );
    for index in 0..4 {
        fx.turn(&bot, &format!("step {index}"), "done");
    }
    bot
}

/// Take the one slot background work may use, leaving one free.
async fn busy_background(fx: &Fixture) -> Permit {
    queue(&fx.state).set_limit(2);
    queue(&fx.state)
        .acquire(SessionId::new(), Urgency::background())
        .await
        .unwrap()
}

async fn until_queued(fx: &Fixture, calls: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while queue(&fx.state).queued() < calls {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("calls queued");
}

#[tokio::test]
async fn an_idle_compaction_waits_until_someone_waits_for_it() {
    let fx = fixture();
    let bot = with_facts(&fx);
    let patch = BotPatch {
        auto_compact_on_idle: Some(true),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    let _held = busy_background(&fx).await;
    let mut events = fx.state.event_bus.subscribe();

    let state = fx.state.clone();
    let sweep = tokio::spawn(async move {
        let later = chrono::Utc::now() + chrono::Duration::hours(2);
        sweep_idle_bot_compactions(&state, later).await
    });
    // Only the summary waits; Bot Context runs in the background after compaction finishes.
    until_queued(&fx, 1).await;
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::UtilityQueued { waiting: true, .. })
    })
    .await;
    assert!(is_compacting(&bot.session_id));

    hurry(&bot.session_id);
    assert_eq!(sweep.await.unwrap(), 1);
}

#[tokio::test]
async fn a_requested_compaction_uses_the_free_slot_at_once() {
    let fx = fixture();
    let bot = with_facts(&fx);
    let _held = busy_background(&fx).await;
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
}

#[tokio::test]
async fn update_now_moves_a_queued_hourly_update_up() {
    let fx = fixture();
    let bot = with_facts(&fx);
    let _held = busy_background(&fx).await;
    let mut events = fx.state.event_bus.subscribe();

    assert!(try_spawn_update(&fx.state, &bot.id, "hourly"));
    until_queued(&fx, 1).await;
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextProgress { queued: true, .. })
    })
    .await;
    // Stopping the chat leaves the update in the queue.
    queue(&fx.state).remove_stopped(bot.session_id);
    assert_eq!(queue(&fx.state).queued(), 1);

    assert!(!try_spawn_update(&fx.state, &bot.id, "manual"));
    wait_for(&mut events, finished).await;
    assert_eq!(fx.texts(&bot), ["Deploy from branch release/7"]);
}

#[tokio::test]
async fn a_combine_banner_waits_only_while_no_call_of_the_job_runs() {
    let fx = fixture();
    let sessions = [SessionId::new()];
    register_combine_locks(
        &sessions,
        ActiveCombine {
            job_id: "job-queue-banner".into(),
            stage: "summarizing".into(),
            status: "summarizing".into(),
            completed: 0,
            total: 2,
            error: None,
        },
    );
    let mut events = fx.state.event_bus.subscribe();
    let mut waiting = move || {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                SystemEvent::SessionCombineQueued { waiting, .. } => Some(waiting),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut running = CombineCall::enter(&fx.state, sessions[0]);
    let mut queued = CombineCall::enter(&fx.state, sessions[0]);
    queued.observe(&UtilityEvent::Queued);
    assert!(waiting().is_empty(), "another call of the job runs");
    running.observe(&UtilityEvent::Queued);
    assert_eq!(waiting(), [true]);
    running.observe(&UtilityEvent::Dequeued);
    assert_eq!(waiting(), [false]);
    drop(running);
    queued.observe(&UtilityEvent::Queued);
    assert_eq!(waiting(), [true]);
    release_combine_locks(&sessions);
}
