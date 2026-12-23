//! Tests for live steering: a steer waits for the running response and its
//! tools, and only Stop cancels work.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_core::event::{EventBus, SystemEvent};
use mahcode_core::{Message, MessageId, Role, ToolCall};
use tempfile::TempDir;
use tokio::sync::{mpsc, oneshot};

use super::{MockProvider, MockTool, ScriptedTurn};
use crate::agent_registry::AgentRegistry;
use crate::child_control::{ChildControlRegistry, ChildRunState};
use crate::context::{ContextAssembler, ContextConfig};
use crate::subagent::SubagentTool;
use crate::error::AgentError;
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner, SteerInput, TurnResult};
use crate::steer_control::WaitingSteers;

struct Harness {
    runner: SessionRunner,
    provider: MockProvider,
    events: EventBus,
    _dir: TempDir,
}

/// A runner with a mock tool per `(name, milliseconds)`.
fn harness(max_steps: usize, tools: &[(&str, u64)]) -> Harness {
    harness_with(max_steps, tools, WaitingSteers::default())
}

fn harness_with(max_steps: usize, tools: &[(&str, u64)], waiting: WaitingSteers) -> Harness {
    let dir = TempDir::new().unwrap();
    let provider = MockProvider::new("mock");
    let events = EventBus::default();
    let mut registry = mahcode_core::tool::ToolRegistry::new();
    for (name, millis) in tools {
        let log = Arc::new(Mutex::new(Vec::new()));
        let output = format!("{name} finished");
        registry.register(Arc::new(MockTool::new(name, output, Duration::from_millis(*millis), log)));
    }
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("test".to_string()),
        instruction_files: vec![],
        workspace_root: dir.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    });
    let config = RunnerConfig {
        max_steps,
        parallel_tool_execution: false,
        max_provider_retries: 0,
        permission_mode: mahcode_core::PermissionMode::FullAccess,
    };
    let session = mahcode_core::Session::new("test-agent", "test-project", None);
    let runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()),
        registry,
        events.clone(),
        assembler,
        config,
    )
    .with_waiting_steers(waiting);
    Harness { runner, provider, events, _dir: dir }
}

fn call(id: &str, name: &str) -> ToolCall {
    ToolCall { id: id.into(), name: name.into(), arguments: serde_json::json!({}) }
}

fn reply(text: &str, tool_calls: Vec<ToolCall>) -> ScriptedTurn {
    ScriptedTurn { content: vec![text.into()], tool_calls, ..Default::default() }
}

/// Streams in two chunks with a pause, so a steer can arrive mid-response.
fn slow_reply(text: &str, tool_calls: Vec<ToolCall>) -> ScriptedTurn {
    ScriptedTurn {
        content: vec![text.into(), "…".into()],
        tool_calls,
        delay_ms: 60,
        ..Default::default()
    }
}

type Ack = oneshot::Receiver<bool>;

/// Queue a steer the way the server does, persisting it when asked.
fn steer(tx: &mpsc::UnboundedSender<SteerInput>, content: &str) -> Ack {
    send(tx, MessageId::new(), content)
}

/// Like the server, list the message as waiting, then ask for it now.
fn forced(tx: &mpsc::UnboundedSender<SteerInput>, waiting: &WaitingSteers, contents: &[&str]) -> Vec<Ack> {
    let ids: Vec<_> = contents.iter().map(|_| MessageId::new()).collect();
    let acks = ids
        .iter()
        .zip(contents)
        .map(|(id, content)| {
            waiting.add(*id, content, true);
            send(tx, *id, content)
        })
        .collect();
    assert!(waiting.force(ids[0]));
    acks
}

fn send(tx: &mpsc::UnboundedSender<SteerInput>, id: MessageId, content: &str) -> Ack {
    let (ack_tx, ack_rx) = oneshot::channel();
    let (persistence_tx, persistence_rx) = oneshot::channel::<oneshot::Sender<bool>>();
    tx.send(SteerInput {
        id,
        content: content.into(),
        skill_context: String::new(),
        persistence_request: persistence_tx,
        acknowledgment: ack_tx,
        interrupt: false,
    })
    .unwrap();
    tokio::spawn(async move {
        if let Ok(persisted) = persistence_rx.await {
            let _ = persisted.send(true);
        }
    });
    ack_rx
}

/// Run one turn, calling `at` once when the first event matching `when` fires.
async fn run_with<R: Send + 'static>(
    h: &mut Harness,
    cancel: CancellationToken,
    when: fn(&SystemEvent) -> bool,
    at: impl FnOnce(&mpsc::UnboundedSender<SteerInput>) -> R + Send + 'static,
) -> (Result<TurnResult, AgentError>, R) {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut events = h.events.subscribe();
    let driver = tokio::spawn(async move {
        loop {
            let event = events.recv().await.expect("event stream");
            if when(&event) {
                return at(&tx);
            }
        }
    });
    let result = h.runner.run_turn_with_inputs(vec!["start".into()], cancel, rx).await;
    (result, driver.await.unwrap())
}

fn tool_started(event: &SystemEvent) -> bool {
    matches!(event, SystemEvent::ToolStarted { .. })
}

fn first_token(event: &SystemEvent) -> bool {
    matches!(event, SystemEvent::TokenDelta { .. })
}

/// `role:text` per history message, tool results by their output.
fn history(messages: &[Message]) -> Vec<String> {
    messages
        .iter()
        .map(|m| match m.role {
            Role::User => format!("user:{}", m.content),
            Role::Assistant => format!("assistant:{}", m.content),
            _ => format!("tool:{}", m.tool_results[0].output),
        })
        .collect()
}

#[tokio::test]
async fn steer_during_generation_runs_the_pending_tools_first() {
    let mut h = harness(5, &[("read", 1)]);
    h.provider.queue_turn(slow_reply("calling", vec![call("c1", "read")]));
    h.provider.queue_turn(reply("seen", vec![]));

    let (result, ack) = run_with(&mut h, CancellationToken::new(), first_token, |tx| steer(tx, "also this")).await;

    assert!(matches!(result, Ok(TurnResult::Completed { steps: 2, .. })));
    assert!(ack.await.unwrap());
    assert_eq!(
        history(h.runner.messages()),
        ["user:start", "assistant:calling…", "tool:read finished", "user:also this", "assistant:seen"]
    );
    assert!(!h.runner.messages()[2].tool_results[0].is_error);
}

#[tokio::test]
async fn steers_wait_for_every_running_tool_and_keep_their_order() {
    for name in ["shell", "subagent"] {
        let mut h = harness(5, &[(name, 60), ("read", 1)]);
        h.provider.queue_turn(reply("working", vec![call("c1", name), call("c2", "read")]));
        h.provider.queue_turn(reply("seen", vec![]));

        let (result, acks) = run_with(&mut h, CancellationToken::new(), tool_started, |tx| {
            [steer(tx, "first"), steer(tx, "second")]
        })
        .await;

        assert!(result.is_ok());
        for ack in acks {
            assert!(ack.await.unwrap());
        }
        assert_eq!(
            history(h.runner.messages()),
            [
                "user:start".to_string(),
                "assistant:working".into(),
                format!("tool:{name} finished"),
                "tool:read finished".into(),
                "user:first".into(),
                "user:second".into(),
                "assistant:seen".into(),
            ]
        );
    }
}

#[tokio::test]
async fn steer_during_the_final_answer_continues_the_turn() {
    let mut h = harness(5, &[]);
    h.provider.queue_turn(slow_reply("done", vec![]));
    h.provider.queue_turn(reply("more", vec![]));

    let (result, ack) = run_with(&mut h, CancellationToken::new(), first_token, |tx| steer(tx, "wait")).await;

    assert!(matches!(result, Ok(TurnResult::Completed { steps: 2, .. })));
    assert!(ack.await.unwrap());
    assert_eq!(
        history(h.runner.messages()),
        ["user:start", "assistant:done…", "user:wait", "assistant:more"]
    );
}

#[tokio::test]
async fn stop_cancels_a_running_tool_at_once_and_refuses_the_waiting_steer() {
    let mut h = harness(5, &[("shell", 30_000)]);
    h.provider.queue_turn(reply("working", vec![call("c1", "shell")]));
    let cancel = CancellationToken::new();
    let stop = cancel.clone();

    let started = std::time::Instant::now();
    let (result, ack) = run_with(&mut h, cancel, tool_started, move |tx| {
        let ack = steer(tx, "too late");
        stop.cancel();
        ack
    })
    .await;

    assert!(matches!(result, Err(AgentError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!ack.await.unwrap());
}

/// With no step left to answer it, a steer is handed back, not swallowed.
#[tokio::test]
async fn steer_is_refused_when_no_step_is_left() {
    for calls in [vec![], vec![call("c1", "read")]] {
        let mut h = harness(1, &[("read", 1)]);
        h.provider.queue_turn(slow_reply("last", calls));

        let (result, ack) = run_with(&mut h, CancellationToken::new(), first_token, |tx| steer(tx, "more")).await;

        assert!(result.is_ok());
        assert!(!ack.await.unwrap());
        assert!(!history(h.runner.messages()).contains(&"user:more".to_string()));
    }
}

#[tokio::test]
async fn steer_is_refused_when_the_turn_stops_for_a_question() {
    let mut h = harness(5, &[("question", 1)]);
    h.provider.queue_turn(slow_reply("asking", vec![call("q1", "question")]));

    let (result, ack) = run_with(&mut h, CancellationToken::new(), first_token, |tx| steer(tx, "note")).await;

    assert!(matches!(result, Ok(TurnResult::QuestionAsked { .. })));
    assert!(!ack.await.unwrap());
}

/// "Interrupt and send now" during tools: finished results stay, the running
/// and unstarted calls are closed, and the same turn goes on.
#[tokio::test]
async fn forcing_cancels_running_tools_and_delivers_every_waiting_message() {
    let waiting = WaitingSteers::default();
    let mut h = harness_with(5, &[("read", 1), ("shell", 30_000)], waiting.clone());
    h.provider.queue_turn(reply("working", vec![call("c1", "read"), call("c2", "shell")]));
    h.provider.queue_turn(reply("seen", vec![]));

    let list = waiting.clone();
    let (result, click) = run_with(&mut h, CancellationToken::new(), tool_started, move |tx| {
        let tx = tx.clone();
        tokio::spawn(async move {
            // Let the quick call finish first.
            tokio::time::sleep(Duration::from_millis(100)).await;
            forced(&tx, &list, &["first", "second"])
        })
    })
    .await;

    assert!(matches!(result, Ok(TurnResult::Completed { steps: 2, .. })), "{result:?}");
    for ack in click.await.unwrap() {
        assert!(ack.await.unwrap());
    }
    assert!(waiting.list().is_empty());
    assert_eq!(
        history(h.runner.messages()),
        [
            "user:start",
            "assistant:working",
            "tool:read finished",
            "tool:interrupted by the user's message",
            "user:first",
            "user:second",
            "assistant:seen",
        ]
    );
}

#[tokio::test]
async fn forcing_during_generation_keeps_the_text_shown_and_drops_the_calls() {
    let waiting = WaitingSteers::default();
    let mut h = harness_with(5, &[("read", 1)], waiting.clone());
    let mut slow = slow_reply("half", vec![call("c1", "read")]);
    slow.delay_ms = 500;
    h.provider.queue_turn(slow);
    h.provider.queue_turn(reply("seen", vec![]));

    let (result, acks) = run_with(&mut h, CancellationToken::new(), first_token, move |tx| {
        forced(tx, &waiting, &["now"])
    })
    .await;

    assert!(result.is_ok());
    for ack in acks {
        assert!(ack.await.unwrap());
    }
    assert_eq!(history(h.runner.messages()), ["user:start", "assistant:half", "user:now", "assistant:seen"]);
    assert!(h.runner.messages()[1].tool_calls.is_empty());
}

#[tokio::test]
async fn forcing_a_message_already_taken_interrupts_nothing() {
    let waiting = WaitingSteers::default();
    let mut h = harness_with(5, &[("read", 1), ("shell", 100)], waiting.clone());
    h.provider.queue_turn(reply("one", vec![call("c1", "read")]));
    h.provider.queue_turn(reply("two", vec![call("c2", "shell")]));
    h.provider.queue_turn(reply("done", vec![]));
    let id = MessageId::new();
    let list = waiting.clone();
    let mut events = h.events.subscribe();
    let click = tokio::spawn(async move {
        loop {
            if let Ok(SystemEvent::ToolStarted { call_id, .. }) = events.recv().await
                && call_id == "c2"
            {
                return list.force(id);
            }
        }
    });

    let (result, ack) = run_with(&mut h, CancellationToken::new(), tool_started, move |tx| {
        waiting.add(id, "note", true);
        send(tx, id, "note")
    })
    .await;

    assert!(result.is_ok());
    assert!(ack.await.unwrap());
    assert!(!click.await.unwrap());
    assert!(history(h.runner.messages()).contains(&"tool:shell finished".to_string()));
}

#[tokio::test]
async fn stop_wins_over_a_forced_message() {
    let waiting = WaitingSteers::default();
    let mut h = harness_with(5, &[("shell", 30_000)], waiting.clone());
    h.provider.queue_turn(reply("working", vec![call("c1", "shell")]));
    let cancel = CancellationToken::new();
    let stop = cancel.clone();

    let (result, _acks) = run_with(&mut h, cancel, tool_started, move |tx| {
        stop.cancel();
        forced(tx, &waiting, &["now"])
    })
    .await;

    assert!(matches!(result, Err(AgentError::Cancelled)));
    assert!(!history(h.runner.messages()).contains(&"user:now".to_string()));
}

/// A real foreground subagent: forcing stops the child too, and its end is
/// recorded before the parent goes on.
#[tokio::test]
async fn forcing_stops_a_foreground_subagent() {
    let waiting = WaitingSteers::default();
    let mut h = harness_with(5, &[], waiting.clone());
    let children = ChildControlRegistry::default();
    let subagent = SubagentTool::new(
        AgentRegistry::default(),
        Arc::new(h.provider.clone()),
        mahcode_core::tool::ToolRegistry::new(),
        h.events.clone(),
        h._dir.path().to_path_buf(),
    )
    .with_child_control_registry(children.clone());
    h.runner.tools_mut().register(Arc::new(subagent));

    let mut delegate = call("c1", "subagent");
    delegate.arguments = serde_json::json!({ "name": "helper", "prompt": "dig", "system_prompt": "Dig.", "model": "mock/test-model" });
    h.provider.queue_turn(reply("delegating", vec![delegate]));
    let mut child = slow_reply("digging", vec![]);
    child.delay_ms = 500;
    h.provider.queue_turn(child);
    h.provider.queue_turn(reply("seen", vec![]));

    let child_speaks = |event: &SystemEvent| matches!(event, SystemEvent::TokenDelta { delta, .. } if delta == "digging");
    let (result, acks) = run_with(&mut h, CancellationToken::new(), child_speaks, move |tx| {
        forced(tx, &waiting, &["stop digging"])
    })
    .await;

    assert!(result.is_ok(), "{result:?}");
    for ack in acks {
        assert!(ack.await.unwrap());
    }
    let parent = h.runner.session().id;
    let handles = children.list_authorized(parent).unwrap();
    assert_eq!(handles.len(), 1);
    assert_eq!(handles[0].state(), ChildRunState::Stopped, "{:?}", handles[0].latest_outcome().await);
    assert!(history(h.runner.messages()).contains(&"tool:interrupted by the user's message".to_string()));
}
