//! MCP `send_message` delivery: steering a busy session, starting or queueing
//! turns, and falling back when a steer cannot be taken.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::SkillRegistry;
use mahcode_core::{Role, Session, SessionId, SessionStatus};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::Semaphore;

use crate::db::{Database, ProjectRecord, SessionStopSource};
use crate::mcp::JsonRpcRequest;
use crate::routes::ActiveSteerSession;
use crate::{AppState, TranscriptManager};

/// Replies `reply N`; the first call blocks until [`Fixture::release`] when
/// gated, or forever when hanging.
struct GatedProvider {
    calls: AtomicUsize,
    gate: Option<Arc<Semaphore>>,
    hang: bool,
}

#[async_trait]
impl LlmProvider for GatedProvider {
    fn provider_name(&self) -> &'static str {
        "send-message-test"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        if index == 0 {
            if self.hang {
                return Ok(Box::pin(stream::pending()));
            }
            if let Some(gate) = &self.gate {
                gate.acquire().await.unwrap().forget();
            }
        }
        let chunks = [
            StreamChunk::Content(format!("reply {index}")),
            StreamChunk::Done(None),
        ];
        Ok(Box::pin(stream::iter(chunks.map(Ok))))
    }
}

struct Fixture {
    _dir: TempDir,
    state: AppState,
    id: SessionId,
    provider: Arc<GatedProvider>,
    gate: Arc<Semaphore>,
}

impl Fixture {
    fn calls(&self) -> usize {
        self.provider.calls.load(Ordering::SeqCst)
    }

    fn release(&self) {
        self.gate.add_permits(1);
    }
}

fn fixture(gated: bool, hang: bool) -> Fixture {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    db.insert_project(&ProjectRecord {
        id: "send-project".into(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "send".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    let id = db
        .insert_session(&Session::new("test-agent", "send-project", None))
        .unwrap();
    let gate = Arc::new(Semaphore::new(0));
    let provider = Arc::new(GatedProvider {
        calls: AtomicUsize::new(0),
        gate: gated.then(|| gate.clone()),
        hang,
    });
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider.clone()),
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        _dir: dir,
        state,
        id,
        provider,
        gate,
    }
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

fn turn_idle(state: &AppState, id: SessionId) -> bool {
    state.db.turn_lock(id).try_lock().is_ok()
        && state.db.get_session(&id).unwrap().unwrap().status != SessionStatus::Running
}

/// Raw `tools/call` result (with `isError`).
async fn call(state: &AppState, name: &str, arguments: Value) -> Value {
    let response = crate::handle_mcp_request(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(1)),
            method: "tools/call".into(),
            params: Some(serde_json::json!({ "name": name, "arguments": arguments })),
        },
    )
    .await;
    response.result.expect("tools/call returns a result")
}

async fn send(state: &AppState, id: SessionId, content: &str, extra: Value) -> Value {
    let mut args = serde_json::json!({ "session_id": id.to_string(), "content": content });
    if let Value::Object(extra) = extra {
        args.as_object_mut().unwrap().extend(extra);
    }
    let result = call(state, "send_message", args).await;
    assert_eq!(
        result["isError"],
        Value::Bool(false),
        "send failed: {result}"
    );
    result["structuredContent"].clone()
}

fn user_messages(state: &AppState, id: SessionId) -> Vec<String> {
    state
        .db
        .list_messages(&id)
        .unwrap()
        .into_iter()
        .filter(|message| message.role == Role::User)
        .map(|message| message.content)
        .collect()
}

fn id_count(state: &AppState, id: SessionId, message_id: &Value) -> usize {
    state
        .db
        .list_messages(&id)
        .unwrap()
        .iter()
        .filter(|message| Value::String(message.id.to_string()) == *message_id)
        .count()
}

/// Start the first turn and wait until it is blocked in the provider.
async fn busy(fixture: &Fixture) {
    let reply = send(&fixture.state, fixture.id, "first", Value::Null).await;
    assert_eq!(reply["delivery"], "started");
    wait_until("the first turn to reach the provider", || {
        fixture.calls() == 1
    })
    .await;
    wait_until("the turn to accept steers", || {
        fixture
            .state
            .active_steers
            .read()
            .unwrap()
            .contains_key(&fixture.id)
    })
    .await;
}

#[tokio::test]
async fn idle_session_starts_a_turn() {
    let fixture = fixture(false, false);
    let (state, id) = (&fixture.state, fixture.id);
    let reply = send(state, id, "hello", serde_json::json!({ "wait": true })).await;
    assert_eq!(reply["delivery"], "started");
    assert_eq!(reply["processing"], Value::Bool(false));
    assert_eq!(fixture.calls(), 1);
    assert_eq!(user_messages(state, id), vec!["hello".to_string()]);
    assert_eq!(id_count(state, id, &reply["message_id"]), 1);
}

#[tokio::test]
async fn busy_session_is_steered_into_the_running_turn() {
    let fixture = fixture(true, false);
    let (state, id) = (&fixture.state, fixture.id);
    busy(&fixture).await;

    let reply = send(state, id, "correction", Value::Null).await;
    assert_eq!(reply["delivery"], "steered");
    assert_eq!(reply["status"], "accepted");
    fixture.release();
    wait_until("the turn to finish", || {
        turn_idle(state, id) && fixture.calls() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert_eq!(
        fixture.calls(),
        2,
        "no extra turn runs after the steered one"
    );
    assert_eq!(
        user_messages(state, id),
        vec!["first".to_string(), "correction".to_string()]
    );
    assert_eq!(
        id_count(state, id, &reply["message_id"]),
        1,
        "persisted once"
    );
}

#[tokio::test]
async fn steered_wait_returns_after_the_running_turn_finishes() {
    let fixture = fixture(true, false);
    let (state, id) = (&fixture.state, fixture.id);
    busy(&fixture).await;

    let waiter = {
        let state = state.clone();
        tokio::spawn(async move {
            send(&state, id, "also this", serde_json::json!({ "wait": true })).await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    fixture.release();
    let reply = waiter.await.unwrap();
    assert_eq!(reply["delivery"], "steered");
    assert_eq!(reply["processing"], Value::Bool(false));
    assert_eq!(reply["timed_out"], Value::Bool(false));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(id_count(state, id, &reply["message_id"]), 1);
}

#[tokio::test]
async fn queue_mode_runs_a_separate_turn_afterwards() {
    let fixture = fixture(true, false);
    let (state, id) = (&fixture.state, fixture.id);
    busy(&fixture).await;

    let reply = send(state, id, "later", serde_json::json!({ "mode": "queue" })).await;
    assert_eq!(reply["delivery"], "queued");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        user_messages(state, id),
        vec!["first".to_string()],
        "not steered"
    );
    fixture.release();
    wait_until("both turns to finish", || {
        turn_idle(state, id) && fixture.calls() == 2
    })
    .await;
    assert_eq!(
        user_messages(state, id),
        vec!["first".to_string(), "later".to_string()]
    );
}

#[tokio::test]
async fn steer_mode_on_idle_session_is_a_tool_error() {
    let fixture = fixture(false, false);
    let (state, id) = (&fixture.state, fixture.id);
    let args = serde_json::json!({ "session_id": id.to_string(), "content": "x", "mode": "steer" });
    let result = call(state, "send_message", args).await;
    assert_eq!(result["isError"], Value::Bool(true));
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no running turn")
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fixture.calls(), 0);
    assert!(user_messages(state, id).is_empty(), "nothing was sent");

    let args = serde_json::json!({ "session_id": id.to_string(), "content": "x", "mode": "bogus" });
    assert_eq!(
        call(state, "send_message", args).await["isError"],
        Value::Bool(true)
    );
}

#[tokio::test]
async fn steer_refused_by_a_finishing_turn_falls_back_to_a_new_turn() {
    let fixture = fixture(false, false);
    let (state, id) = (&fixture.state, fixture.id);
    // A turn that is ending: it receives the steer but its final drain
    // acknowledges `false` without persisting it.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    state.active_steers.write().unwrap().insert(
        id,
        ActiveSteerSession {
            sender: tx,
            waiting: Default::default(),
            forceable: true,
            skills: SkillRegistry::discover(fixture._dir.path()),
        },
    );
    let ending = {
        let state = state.clone();
        tokio::spawn(async move {
            let input: mahcode_agent::SteerInput = rx.recv().await.unwrap();
            state.active_steers.write().unwrap().remove(&id);
            let _ = input.acknowledgment.send(false);
        })
    };

    let reply = send(state, id, "not lost", serde_json::json!({ "wait": true })).await;
    ending.await.unwrap();
    assert_eq!(reply["delivery"], "started");
    assert_eq!(reply["processing"], Value::Bool(false));
    assert_eq!(fixture.calls(), 1);
    assert_eq!(user_messages(state, id), vec!["not lost".to_string()]);
    assert_eq!(
        id_count(state, id, &reply["message_id"]),
        1,
        "same id, persisted once"
    );
}

#[tokio::test]
async fn stop_discards_a_steer_still_waiting_for_the_turn() {
    let fixture = fixture(false, true);
    let (state, id) = (&fixture.state, fixture.id);
    busy(&fixture).await;

    let reply = send(state, id, "pending steer", Value::Null).await;
    assert_eq!(reply["delivery"], "steered");
    let args = serde_json::json!({ "session_id": id.to_string() });
    let stop = call(state, "debug_cancel_subagent", args).await["structuredContent"].clone();
    assert_eq!(stop["sessions"][0]["discarded_turns"], Value::from(1));

    wait_until("the session to settle", || turn_idle(state, id)).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(
        turn_idle(state, id),
        "no fallback turn resurrects the session"
    );
    assert_eq!(fixture.calls(), 1);
    assert_eq!(user_messages(state, id), ["first", "pending steer"]);
    assert_eq!(
        state.db.stop_latch_source(&id).unwrap(),
        Some(SessionStopSource::ManualUser)
    );
}

#[tokio::test]
async fn stream_false_emits_no_notifications() {
    let fixture = fixture(false, false);
    let (state, id) = (&fixture.state, fixture.id);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    let response = crate::handle_mcp_request_streaming(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(10)),
            method: "tools/call".into(),
            params: Some(serde_json::json!({
                "name": "send_message",
                "arguments": {
                    "session_id": id.to_string(),
                    "content": "hello",
                    "wait": true,
                    "stream": false
                }
            })),
        },
        Some(tx),
    )
    .await;

    let result = response.result.expect("tools/call returns a result");
    assert_eq!(result["isError"], Value::Bool(false));
    assert_eq!(result["structuredContent"]["delivery"], "started");
    assert!(rx.recv().await.is_none(), "no notifications emitted");
}

#[tokio::test]
async fn stream_true_emits_ordered_text_deltas_and_turn_done() {
    let fixture = fixture(true, false);
    let (state, id) = (&fixture.state, fixture.id);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    let state_clone = state.clone();
    let call_handle = tokio::spawn(async move {
        crate::handle_mcp_request_streaming(
            &state_clone,
            JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(Value::from(42)),
                method: "tools/call".into(),
                params: Some(serde_json::json!({
                    "name": "send_message",
                    "arguments": {
                        "session_id": id.to_string(),
                        "content": "stream me",
                        "wait": true,
                        "stream": true
                    }
                })),
            },
            Some(tx),
        )
        .await
    });

    wait_until("turn to reach provider", || fixture.calls() == 1).await;
    let msg_id = mahcode_core::MessageId::new();
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::ThinkingDelta {
        session_id: id,
        message_id: msg_id,
        delta: "secret thought".into(),
    });
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::TokenDelta {
        session_id: id,
        message_id: msg_id,
        delta: "part-1 ".into(),
    });
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::TokenDelta {
        session_id: id,
        message_id: msg_id,
        delta: "part-2".into(),
    });
    fixture.release();

    let response = call_handle.await.unwrap();
    let result = response.result.expect("tools/call returns a result");
    assert_eq!(result["isError"], Value::Bool(false));
    let sc = &result["structuredContent"];
    assert_eq!(sc["delivery"], "started");
    assert_eq!(sc["processing"], Value::Bool(false));
    assert_eq!(sc["timed_out"], Value::Bool(false));

    let mut notes = Vec::new();
    while let Some(item) = rx.recv().await {
        notes.push(item);
    }

    let types: Vec<&str> = notes
        .iter()
        .map(|n| n["params"]["type"].as_str().unwrap())
        .collect();
    assert!(
        !types.contains(&"thinking_delta"),
        "thinking_delta must be excluded by default: {types:?}"
    );
    let text_deltas: Vec<&str> = notes
        .iter()
        .filter(|n| n["params"]["type"] == "text_delta")
        .map(|n| n["params"]["delta"].as_str().unwrap())
        .collect();
    assert!(
        text_deltas.windows(2).any(|w| w == ["part-1 ", "part-2"])
            || (text_deltas.contains(&"part-1 ") && text_deltas.contains(&"part-2")),
        "expected ordered text_deltas, got {text_deltas:?}"
    );
    let last = notes.last().expect("turn_done present");
    assert_eq!(last["params"]["type"], "turn_done");
    assert_eq!(last["params"]["timed_out"], Value::Bool(false));
    assert_eq!(last["params"]["request_id"], Value::from(42));
}

#[tokio::test]
async fn stream_timeout_emits_turn_done_and_stops_listener() {
    let fixture = fixture(false, true);
    let (state, id) = (&fixture.state, fixture.id);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    let response = crate::handle_mcp_request_streaming(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from("t1")),
            method: "tools/call".into(),
            params: Some(serde_json::json!({
                "name": "send_message",
                "arguments": {
                    "session_id": id.to_string(),
                    "content": "hang",
                    "wait": true,
                    "stream": true,
                    "timeout_ms": 80
                }
            })),
        },
        Some(tx),
    )
    .await;

    let result = response.result.expect("tools/call returns a result");
    assert_eq!(result["structuredContent"]["timed_out"], Value::Bool(true));

    let mut notes = Vec::new();
    while let Some(item) = rx.recv().await {
        notes.push(item);
    }
    let last = notes.last().expect("turn_done emitted on timeout");
    assert_eq!(last["params"]["type"], "turn_done");
    assert_eq!(last["params"]["timed_out"], Value::Bool(true));
    assert_eq!(last["params"]["request_id"], Value::String("t1".into()));

    // Clean up hanging turn.
    let _ = call(state, "debug_cancel_subagent", serde_json::json!({ "session_id": id.to_string() })).await;
}

// --- message origin (§4.8) ---------------------------------------------------

/// `tools/call` made by session `caller` (as with the session header).
async fn call_as(state: &AppState, caller: SessionId, name: &str, arguments: Value) -> Value {
    let response = crate::mcp::handle_mcp_request_scoped(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(1)),
            method: "tools/call".into(),
            params: Some(serde_json::json!({ "name": name, "arguments": arguments })),
        },
        Some(caller),
        None,
    )
    .await;
    let result = response.result.expect("tools/call returns a result");
    assert_eq!(result["isError"], Value::Bool(false), "call failed: {result}");
    result["structuredContent"].clone()
}

fn origin_of(state: &AppState, session: SessionId, content: &str) -> Option<SessionId> {
    let message = state
        .db
        .list_messages(&session)
        .unwrap()
        .into_iter()
        .find(|m| m.role == Role::User && m.content == content)
        .expect("user message persisted");
    state.db.get_message_origin(message.id).unwrap()
}

#[tokio::test]
async fn create_session_prompt_from_a_caller_is_stamped() {
    let fixture = fixture(false, false);
    let (state, caller) = (&fixture.state, fixture.id);
    state
        .db
        .update_session_title(&caller, Some("Coordinator".into()))
        .unwrap();
    let dir = fixture._dir.path().to_string_lossy().into_owned();
    let created = call_as(
        state,
        caller,
        "create_session",
        serde_json::json!({ "directory": dir, "prompt": "do the task" }),
    )
    .await;
    let child: SessionId = created["id"].as_str().unwrap().parse().unwrap();
    wait_until("the task message", || {
        !user_messages(state, child).is_empty()
    })
    .await;
    assert_eq!(origin_of(state, child, "do the task"), Some(caller));
    let mut body = serde_json::to_value(state.db.list_messages(&child).unwrap()).unwrap();
    crate::message_origin::annotate_message_origins(&state.db, child, &mut body).unwrap();
    let user = &body[0];
    assert_eq!(user["origin_session_id"], caller.to_string());
    assert_eq!(user["origin_title"], "Coordinator");
}

#[tokio::test]
async fn send_message_between_sessions_is_stamped_and_plain_is_not() {
    let fixture = fixture(false, false);
    let state = &fixture.state;
    let target = fixture.id;
    let sender = state
        .db
        .insert_session(&Session::new("test-agent", "send-project", None))
        .unwrap();
    send(state, target, "plain", serde_json::json!({ "wait": true })).await;
    call_as(
        state,
        sender,
        "send_message",
        serde_json::json!({ "session_id": target.to_string(), "content": "from sender", "wait": true }),
    )
    .await;
    assert_eq!(origin_of(state, target, "plain"), None);
    assert_eq!(origin_of(state, target, "from sender"), Some(sender));
    let mut body = serde_json::to_value(state.db.list_messages(&target).unwrap()).unwrap();
    crate::message_origin::annotate_message_origins(&state.db, target, &mut body).unwrap();
    let plain = body
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["content"] == "plain")
        .unwrap();
    assert!(plain["origin_session_id"].is_null() && plain["origin_title"].is_null());
}

#[tokio::test]
async fn user_message_event_carries_the_origin() {
    let fixture = fixture(false, false);
    let state = &fixture.state;
    let sender = state
        .db
        .insert_session(&Session::new("test-agent", "send-project", None))
        .unwrap();
    state
        .db
        .update_session_title(&sender, Some("Boss".into()))
        .unwrap();
    let mut events = state.event_bus.subscribe();
    call_as(
        state,
        sender,
        "send_message",
        serde_json::json!({ "session_id": fixture.id.to_string(), "content": "ping", "wait": true }),
    )
    .await;
    let mut found = None;
    while let Ok(event) = events.try_recv() {
        if let mahcode_core::SystemEvent::UserMessageAdded {
            origin_session_id,
            origin_title,
            ..
        } = event
        {
            found = Some((origin_session_id, origin_title));
        }
    }
    assert_eq!(found, Some((Some(sender), Some("Boss".to_string()))));
}

#[tokio::test]
async fn send_message_from_automation_stamps_automation_via() {
    let fixture = fixture(false, false);
    let state = &fixture.state;
    let target = fixture.id;
    let auto_session = state
        .db
        .insert_session(&Session::new("test-agent", "send-project", None))
        .unwrap();
    state
        .db
        .set_session_automation(&auto_session, "auto-mailbox")
        .unwrap();
    let mut events = state.event_bus.subscribe();
    call_as(
        state,
        auto_session,
        "send_message",
        serde_json::json!({
            "session_id": target.to_string(),
            "content": "Новое в mailbox от коворкеров (автопроверка)",
            "wait": true
        }),
    )
    .await;

    let mut event_via = None;
    while let Ok(event) = events.try_recv() {
        if let mahcode_core::SystemEvent::UserMessageAdded { via, .. } = event {
            event_via = via;
        }
    }
    assert_eq!(event_via.as_deref(), Some("automation"));

    let mut body = serde_json::to_value(state.db.list_messages(&target).unwrap()).unwrap();
    crate::message_origin::annotate_message_origins(&state.db, target, &mut body).unwrap();
    let msg = body
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["content"] == "Новое в mailbox от коворкеров (автопроверка)")
        .unwrap();
    assert_eq!(msg["origin_session_id"], auto_session.to_string());
    assert_eq!(msg["via"], "automation");
}

#[tokio::test]
async fn held_waiting_list_carries_origin_metadata() {
    let fixture = fixture(false, false);
    let state = &fixture.state;
    let target = fixture.id;
    let sender = state
        .db
        .insert_session(&Session::new("test-agent", "send-project", None))
        .unwrap();
    state
        .db
        .update_session_title(&sender, Some("CTO".into()))
        .unwrap();
    let message_id = mahcode_core::MessageId::new();
    let group_id = mahcode_core::MessageId::new();
    let held = crate::db_held_messages::HeldMessage {
        id: message_id,
        group: group_id,
        content: "От CTO: проверь сборку".into(),
        model: None,
        origin: Some(sender),
        via: Some("automation".into()),
        hold_reason: "compaction".into(),
        resume_at: None,
    };
    state
        .db
        .hold_message(target, &held)
        .unwrap();

    let waiting = crate::held_messages::waiting_list(state, target);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].origin_session_id, Some(sender));
    assert_eq!(waiting[0].origin_title.as_deref(), Some("CTO"));
    assert_eq!(waiting[0].via.as_deref(), Some("automation"));
}
