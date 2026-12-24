//! Who may block on a session, and whether a bot that may not is always woken.

use std::sync::Arc;
use std::time::Duration;

use mahcode_core::tool::{AsyncTool, ToolContext};
use mahcode_core::{MessageId, Session, SessionId, SessionStatus};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::automation_test_support::{PROJECT, harness};
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
use crate::mcp::{JsonRpcRequest, handle_mcp_request_scoped};
use crate::routes::AppState;
use crate::session_wake::{
    BoundedDedup, Deliver, WorkerWakeEvent, flush_due_wakes, handle_wake_event,
};

fn session(state: &AppState, parent: Option<SessionId>) -> SessionId {
    let session = Session::new("Code", PROJECT, parent);
    state.db.insert_session(&session).unwrap();
    state.db.update_session_status(&session.id, SessionStatus::Idle).unwrap();
    session.id
}

fn bot(state: &AppState) -> SessionId {
    let id = session(state, None);
    let now = chrono::Utc::now().timestamp_millis();
    state
        .db
        .insert_bot(&BotRecord {
            id: format!("bot-{id}"),
            project_id: PROJECT.into(),
            session_id: id,
            name: format!("Bot {id}"),
            description: String::new(),
            icon: "bot".into(),
            color: "purple".into(),
            instructions: String::new(),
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
        })
        .unwrap();
    id
}

fn running(state: &AppState, owner: Option<SessionId>) -> SessionId {
    let id = session(state, None);
    state.db.set_session_owner(&id, owner.as_ref()).unwrap();
    state.db.update_session_status(&id, SessionStatus::Running).unwrap();
    id
}

fn finish(state: &AppState, id: SessionId, outcome: &str) {
    state.db.finish_session_run(&id, SessionStatus::Idle, outcome).unwrap();
}

/// A `tools/call` or `tools/list` through the MCP endpoint, as `caller`.
async fn mcp(state: &AppState, caller: Option<SessionId>, method: &str, params: Value) -> Value {
    let request: JsonRpcRequest = serde_json::from_value(
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
    )
    .unwrap();
    let response = handle_mcp_request_scoped(state, request, caller, None).await;
    response.result.expect("result")
}

async fn call(state: &AppState, caller: Option<SessionId>, tool: &str, args: Value) -> Value {
    let result = mcp(state, caller, "tools/call", json!({"name": tool, "arguments": args})).await;
    assert_eq!(result["isError"], false, "{result}");
    result["structuredContent"].clone()
}

async fn wait(state: &AppState, caller: Option<SessionId>, target: SessionId) -> Value {
    let args = json!({"session_id": target.to_string(), "timeout_ms": 40});
    call(state, caller, "wait_for_session", args).await
}

fn ended(state: &AppState, target: SessionId, delivered: &mut BoundedDedup, deliver: &Deliver) {
    let event = WorkerWakeEvent::StatusChanged { session_id: target, status: SessionStatus::Idle };
    handle_wake_event(state, event, delivered, deliver);
}

type Wakes = mpsc::UnboundedReceiver<(SessionId, String)>;

fn collector() -> (Deliver, Wakes) {
    let (tx, rx) = mpsc::unbounded_channel();
    let deliver: Deliver = Arc::new(move |bot, _target, text| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send((bot, text));
        })
    });
    (deliver, rx)
}

async fn next(rx: &mut Wakes) -> Option<(SessionId, String)> {
    tokio::time::timeout(Duration::from_millis(200), rx.recv()).await.ok().flatten()
}

fn native(state: &AppState, caller: SessionId, name: &str) -> Option<Arc<dyn AsyncTool>> {
    let mut registry = mahcode_core::tool::ToolRegistry::new();
    crate::native_mcp::register(&mut registry, state, Some(caller));
    registry.remove(&format!("{}{name}", crate::native_mcp::PREFIX))
}

#[tokio::test]
async fn unknown_ordinary_and_subagent_callers_still_block() {
    let h = harness();
    let state = &h.state;
    let ordinary = session(state, None);
    let subagent = session(state, Some(bot(state)));
    let target = running(state, Some(ordinary));
    for caller in [None, Some(ordinary), Some(subagent)] {
        let report = wait(state, caller, target).await;
        assert_eq!(report["timed_out"], true, "{caller:?}");
        assert!(report.get("note").is_none());
    }
    assert!(state.db.watchers_of(target).unwrap().is_empty());
}

#[tokio::test]
async fn a_bot_on_an_external_cli_gets_its_own_workers_at_once() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    for tool in ["wait_for_session", "wait_idle"] {
        let args = json!({"session_id": worker.to_string(), "timeout_ms": 600_000});
        let report = call(state, Some(bot), tool, args).await;
        assert_eq!((report["processing"].clone(), report["timed_out"].clone()), (json!(true), json!(false)));
        assert_eq!(report["note"], crate::bot_wait::WOKEN_NOTE);
        assert_eq!(report["latest_result"], Value::Null);
    }
    assert!(state.db.watchers_of(worker).unwrap().is_empty(), "ownership already wakes it");

    let status = json!({"session_id": worker.to_string()});
    let read = call(state, Some(bot), "get_session_status", status.clone()).await;
    assert_eq!(read["note"], crate::bot_wait::WOKEN_NOTE);
    assert!(call(state, None, "get_session_status", status).await.get("note").is_none());

    finish(state, worker, "completed");
    let report = wait(state, Some(bot), worker).await;
    assert!(report.get("note").is_none(), "nothing to promise once it is done");
    assert_eq!(report["processing"], false);
}

#[tokio::test]
async fn a_native_bot_has_no_wait_tool_and_send_message_does_not_block() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    assert!(native(state, bot, "wait_for_session").is_none());
    assert!(native(state, bot, "wait_idle").is_none());
    assert!(native(state, session(state, None), "wait_for_session").is_some());

    // A stale tool list may still pass `wait`.
    let ctx = ToolContext::new(bot, MessageId::new(), h.dir.path().to_path_buf());
    let args = json!({"session_id": worker.to_string(), "content": "more", "wait": true, "timeout_ms": 600_000});
    let send = native(state, bot, "send_message").unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), send.execute(&ctx, "c1", args))
        .await
        .expect("does not block")
        .unwrap();
    assert!(result.output.contains("You get a message here"), "{}", result.output);
}

#[tokio::test]
async fn a_session_the_bot_does_not_own_is_watched_once() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let target = running(state, None);
    assert_eq!(wait(state, Some(bot), target).await["note"], crate::bot_wait::WOKEN_NOTE);
    assert_eq!(state.db.watchers_of(target).unwrap(), vec![bot]);

    let (deliver, mut wakes) = collector();
    let mut seen = BoundedDedup::new(8);
    finish(state, target, "completed");
    ended(state, target, &mut seen, &deliver);
    assert_eq!(next(&mut wakes).await.unwrap().0, bot);
    assert!(state.db.watchers_of(target).unwrap().is_empty());

    // Idle now: the result comes back at once and nothing is registered.
    assert!(wait(state, Some(bot), target).await.get("note").is_none());
    assert!(state.db.watchers_of(target).unwrap().is_empty());
}

#[tokio::test]
async fn two_bots_never_watch_each_other() {
    let h = harness();
    let state = &h.state;
    let (first, second) = (bot(state), bot(state));
    for id in [first, second] {
        state.db.update_session_status(&id, SessionStatus::Running).unwrap();
    }
    assert_eq!(wait(state, Some(first), second).await["note"], crate::bot_wait::WOKEN_NOTE);
    let refused = wait(state, Some(second), first).await;
    assert!(refused["note"].as_str().unwrap().contains("waiting on you"));
    assert!(state.db.watchers_of(first).unwrap().is_empty());
}

#[tokio::test]
async fn a_wake_the_bot_cannot_take_is_delivered_later() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    let (deliver, mut wakes) = collector();
    state.db.set_stop_latch(&bot, crate::db::SessionStopSource::ManualUser).unwrap();
    finish(state, worker, "completed");
    ended(state, worker, &mut BoundedDedup::new(8), &deliver);
    flush_due_wakes(state, &deliver);
    assert!(next(&mut wakes).await.is_none(), "the bot is stopped");

    state.db.clear_stop_latch(&bot).unwrap();
    flush_due_wakes(state, &deliver);
    assert!(next(&mut wakes).await.unwrap().1.contains("finished: completed"));
    flush_due_wakes(state, &deliver);
    assert!(next(&mut wakes).await.is_none(), "once");
}

#[tokio::test]
async fn a_stopped_worker_wakes_its_bot() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    let (deliver, mut wakes) = collector();
    finish(state, worker, "cancelled");
    ended(state, worker, &mut BoundedDedup::new(8), &deliver);
    assert!(next(&mut wakes).await.unwrap().1.contains("finished: stopped"));
}

#[tokio::test]
async fn a_restart_owes_every_interrupted_worker_and_watch() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    let watched = running(state, None);
    state.db.watch_session(bot, watched).unwrap();
    crate::recover_interrupted_sessions(&state.db).unwrap();

    let (deliver, mut wakes) = collector();
    flush_due_wakes(state, &deliver);
    let mut texts = vec![next(&mut wakes).await.unwrap().1, next(&mut wakes).await.unwrap().1];
    texts.sort();
    assert!(texts.iter().all(|text| text.contains("finished: faulted")), "{texts:?}");
    assert!(texts.iter().any(|text| text.contains(&worker.to_string())));
}

#[tokio::test]
async fn deleting_either_session_removes_the_watch() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let (first, second) = (session(state, None), session(state, None));
    state.db.watch_session(bot, first).unwrap();
    state.db.watch_session(bot, second).unwrap();
    state.db.delete_session(&first).unwrap();
    assert!(state.db.watchers_of(first).unwrap().is_empty());
    state.db.delete_session(&bot).unwrap();
    assert!(state.db.watchers_of(second).unwrap().is_empty());
}

#[tokio::test]
async fn a_bots_new_session_belongs_to_it_and_keeps_the_other_defaults() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let created = call(state, Some(bot), "create_session", json!({"directory": h.dir.path()})).await;
    assert_eq!(created["owner_session_id"], bot.to_string());
    assert_eq!(created["note"], "You get a message here when it finishes or needs input.");
    assert_eq!(created["hidden"], false);
    assert_eq!(created["ttl_seconds"], Value::Null);

    let ordinary = session(state, None);
    let args = json!({"directory": h.dir.path(), "parent_session_id": ordinary.to_string()});
    let other = call(state, Some(ordinary), "create_session", args).await;
    assert!(other.get("note").is_none());
}

#[tokio::test]
async fn deleting_a_running_worker_tells_the_bot() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let worker = running(state, Some(bot));
    let record = state.db.get_session(&worker).unwrap().unwrap();
    // A stopped bot, so no turn is started by the test.
    state.db.set_stop_latch(&bot, crate::db::SessionStopSource::ManualUser).unwrap();
    crate::session_wake::announce_deletion(state, &[record]).await;
    assert_eq!(state.db.get_session(&worker).unwrap().unwrap().owner_session_id, None);
}

#[tokio::test]
async fn an_external_bots_tool_list_has_no_way_to_wait() {
    let h = harness();
    let state = &h.state;
    let bot = bot(state);
    let list = mcp(state, Some(bot), "tools/list", json!({})).await;
    for tool in list["tools"].as_array().unwrap() {
        assert_no_waiting(tool["name"].as_str().unwrap(), tool);
    }
    for caller in [None, Some(session(state, None))] {
        let list = mcp(state, caller, "tools/list", json!({})).await;
        let text = list.to_string();
        assert!(text.contains("wait_for_session") && text.contains("timeout_seconds"));
        assert!(!text.contains("Project Bot is") && !text.contains("get a message here"), "{text}");
    }
}

/// No wait tool, no wait option, and no advice about waiting.
fn assert_no_waiting(name: &str, tool: &Value) {
    let text = tool.to_string().to_lowercase();
    assert!(!name.ends_with("wait_for_session") && !name.ends_with("wait_idle"), "{name}");
    for word in ["wait_for_session", "wait_idle", "wait=", "poll"] {
        assert!(!text.contains(word), "{name} mentions {word}: {text}");
    }
    let properties = &tool["inputSchema"]["properties"];
    if name.ends_with("send_message") {
        for option in ["wait", "stream", "include_thinking", "timeout_ms", "timeout_seconds"] {
            assert!(properties.get(option).is_none(), "{name}.{option}");
        }
    }
}
