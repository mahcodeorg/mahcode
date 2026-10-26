//! Unit tests for the lifecycle hook module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `hook.rs`.

use std::sync::{Arc, Mutex};

use crate::{BoxFuture, MessageId, SessionId};
use serde_json::json;

use super::*;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn session_id() -> SessionId {
    SessionId::new()
}
fn message_id() -> MessageId {
    MessageId::new()
}
fn pre_tool_event() -> HookEvent {
    HookEvent::PreTool {
        session_id: session_id(),
        message_id: message_id(),
        call_id: "call_1".to_string(),
        tool_name: "shell".to_string(),
        arguments: json!({"command": "echo hi"}),
    }
}

fn watchdog_tick(session_id: SessionId, consecutive_steps: usize) -> HookEvent {
    HookEvent::WatchdogTick {
        session_id,
        consecutive_steps,
    }
}

// ---------------------------------------------------------------------------
// Mock handlers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct PassHandler;
impl HookHandler for PassHandler {
    fn name(&self) -> &str {
        "pass"
    }

    fn handle<'a>(
        &'a self,
        _event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        Box::pin(async { Ok(HookDecision::Pass) })
    }
}
#[derive(Debug, Clone, Copy, Default)]
struct BlockHandler;

impl HookHandler for BlockHandler {
    fn name(&self) -> &str {
        "block"
    }

    fn handle<'a>(
        &'a self,
        event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        let decision = if matches!(event, HookEvent::PreTool { .. }) {
            HookDecision::BlockTool {
                reason: "blocked by test handler".to_string(),
            }
        } else {
            HookDecision::Pass
        };
        Box::pin(async { Ok(decision) })
    }
}
#[derive(Debug, Clone, Copy, Default)]
struct SlapHandler;

impl HookHandler for SlapHandler {
    fn name(&self) -> &str {
        "slap"
    }

    fn handle<'a>(
        &'a self,
        event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        let decision = if let HookEvent::WatchdogTick {
            session_id,
            consecutive_steps,
        } = event
        {
            HookDecision::Slap {
                corrective_prompt: format!("slow down for session {session_id} at {consecutive_steps} steps"),
                restart_turn: true,
            }
        } else {
            HookDecision::Pass
        };
        Box::pin(async { Ok(decision) })
    }
}
#[derive(Debug, Clone, Copy, Default)]
struct FailingHandler;

impl HookHandler for FailingHandler {
    fn name(&self) -> &str {
        "failing"
    }

    fn handle<'a>(
        &'a self,
        _event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        Box::pin(async { Err(HookError::ExecutionFailed("boom".to_string())) })
    }
}
#[derive(Debug, Clone)]
struct FixedDecisionHandler {
    name: &'static str,
    decision: HookDecision,
}

impl FixedDecisionHandler {
    fn new(name: &'static str, decision: HookDecision) -> Self {
        Self { name, decision }
    }
}

impl HookHandler for FixedDecisionHandler {
    fn name(&self) -> &str {
        self.name
    }

    fn handle<'a>(
        &'a self,
        _event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        Box::pin(async { Ok(self.decision.clone()) })
    }
}
#[derive(Debug)]
struct OrderSpy {
    name: &'static str,
    log: Arc<Mutex<Vec<String>>>,
}

impl OrderSpy {
    fn new(name: &'static str, log: Arc<Mutex<Vec<String>>>) -> Self {
        Self { name, log }
    }
}

impl HookHandler for OrderSpy {
    fn name(&self) -> &str {
        self.name
    }

    fn handle<'a>(
        &'a self,
        _event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>> {
        let name = self.name.to_string();
        let log = Arc::clone(&self.log);
        Box::pin(async move {
            log.lock().expect("log mutex not poisoned").push(name);
            Ok(HookDecision::Pass)
        })
    }
}

// ---------------------------------------------------------------------------
// Handler-level tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn pass_handler_returns_pass() {
    let handler = PassHandler;
    assert_eq!(
        handler.handle(&pre_tool_event()).await.unwrap(),
        HookDecision::Pass
    );
}
#[tokio::test]
async fn block_handler_returns_block_tool_on_pre_tool() {
    let handler = BlockHandler;
    assert_eq!(
        handler.handle(&pre_tool_event()).await.unwrap(),
        HookDecision::BlockTool {
            reason: "blocked by test handler".to_string()
        }
    );
    assert_eq!(
        handler
            .handle(&HookEvent::SessionStart {
                session_id: session_id()
            })
            .await
            .unwrap(),
        HookDecision::Pass
    );
}
#[tokio::test]
async fn slap_handler_returns_slap_on_watchdog_tick() {
    let handler = SlapHandler;
    let sid = session_id();
    assert_eq!(
        handler.handle(&watchdog_tick(sid, 42)).await.unwrap(),
        HookDecision::Slap {
            corrective_prompt: format!("slow down for session {sid} at 42 steps"),
            restart_turn: true,
        }
    );
}

// ---------------------------------------------------------------------------
// Registry tests
// ---------------------------------------------------------------------------
#[test]
fn empty_registry_has_no_handlers() {
    let registry = HookRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(registry.handlers().is_empty());

    let defaulted: HookRegistry = Default::default();
    assert!(defaulted.is_empty());
    assert_eq!(defaulted.len(), 0);
}
#[test]
fn register_tracks_handlers() {
    let mut registry = HookRegistry::new();
    registry.register(Arc::new(PassHandler));
    registry.register(Arc::new(BlockHandler));
    assert_eq!(registry.len(), 2);
    assert_eq!(registry.handlers()[0].name(), "pass");
    assert_eq!(registry.handlers()[1].name(), "block");
}
#[tokio::test]
async fn empty_registry_dispatch_returns_no_decisions() {
    let registry = HookRegistry::new();
    let decisions = registry.dispatch(&pre_tool_event()).await.unwrap();
    assert!(decisions.is_empty());
}
#[tokio::test]
async fn dispatch_invokes_handlers_in_registration_order() {
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let mut registry = HookRegistry::new();
    for name in ["first", "second", "third"] {
        registry.register(Arc::new(OrderSpy::new(name, Arc::clone(&log))));
    }

    registry.dispatch(&pre_tool_event()).await.unwrap();

    assert_eq!(
        *log.lock().expect("log mutex not poisoned"),
        vec!["first".to_string(), "second".to_string(), "third".to_string()]
    );
}
#[tokio::test]
async fn dispatch_filters_pass_and_preserves_decision_order() {
    let mut registry = HookRegistry::new();
    registry.register(Arc::new(PassHandler));
    registry.register(Arc::new(FixedDecisionHandler::new(
        "blocker",
        HookDecision::BlockTool {
            reason: "first block".to_string(),
        },
    )));
    registry.register(Arc::new(PassHandler));
    registry.register(Arc::new(FixedDecisionHandler::new(
        "slapper",
        HookDecision::Slap {
            corrective_prompt: "wake up".to_string(),
            restart_turn: false,
        },
    )));

    let decisions = registry.dispatch(&pre_tool_event()).await.unwrap();
    assert_eq!(
        decisions,
        vec![
            HookDecision::BlockTool {
                reason: "first block".to_string()
            },
            HookDecision::Slap {
                corrective_prompt: "wake up".to_string(),
                restart_turn: false,
            }
        ]
    );
}
#[tokio::test]
async fn execution_failed_propagates() {
    let mut registry = HookRegistry::new();
    registry.register(Arc::new(FailingHandler));
    let err = registry.dispatch(&pre_tool_event()).await.unwrap_err();
    assert!(matches!(err, HookError::ExecutionFailed(msg) if msg == "boom"));
}

// ---------------------------------------------------------------------------
// Serialization roundtrip tests have moved to hook_serde_tests.rs.
// ---------------------------------------------------------------------------

