//! Extensible lifecycle hooks and the watchdog slapping architecture.
//!
//! The harness emits [`HookEvent`]s at the boundaries of its work — session
//! and turn lifecycles, tool invocations, agent faults, and watchdog ticks —
//! and every registered [`HookHandler`] observes them. A handler answers with
//! a [`HookDecision`] describing how the harness should react.
//!
//! Decisions form a small, explicit vocabulary:
//!
//! - [`HookDecision::Pass`] — nothing to do; the default.
//! - [`HookDecision::BlockTool`] — veto a tool invocation, with a reason.
//! - [`HookDecision::ToolFeedback`] — replace a tool result with feedback.
//! - [`HookDecision::InjectMessage`] — inject a synthetic message.
//! - [`HookDecision::Slap`] — the watchdog slapping architecture: deliver a
//!   corrective prompt to a runaway agent and, optionally, restart the
//!   current turn so the correction is actually applied.
//!
//! [`HookRegistry`] stores handlers behind `Arc` and dispatches events to
//! them in registration order, so priority is deterministic: the earliest
//! registered handler has the highest priority.

use std::fmt::Debug;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{MessageId, Role, SessionId, ToolResult};
use crate::tool::BoxFuture;

// ---------------------------------------------------------------------------
// HookError
// ---------------------------------------------------------------------------

/// Failure modes of hook handling.
#[derive(Clone, Debug, Error, PartialEq, Serialize, Deserialize)]
pub enum HookError {
    /// A hook handler failed while handling an event.
    #[error("hook handler execution failed: {0}")]
    ExecutionFailed(String),
    /// An internal error occurred inside the hook subsystem itself.
    #[error("internal hook error: {0}")]
    Internal(String),
}

// ---------------------------------------------------------------------------
// HookEvent
// ---------------------------------------------------------------------------

/// Lifecycle and tool-invocation events observable by hook handlers.
///
/// Events are immutable value objects; every variant carries the identifiers
/// needed to route the notification back to the originating session, message,
/// or tool invocation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HookEvent {
    /// A session was created and is now running.
    SessionStart {
        /// The session that started.
        session_id: SessionId,
    },
    /// A session finished.
    SessionEnd {
        /// The session that ended.
        session_id: SessionId,
    },
    /// A turn — one assistant reasoning and tool-execution cycle — started.
    TurnStart {
        /// Session owning the turn.
        session_id: SessionId,
        /// Message the turn belongs to.
        message_id: MessageId,
    },
    /// A turn finished.
    TurnEnd {
        /// Session owning the turn.
        session_id: SessionId,
        /// Message the turn belongs to.
        message_id: MessageId,
    },
    /// The agent was interrupted, e.g. by the user pressing Ctrl+C.
    AgentInterrupted {
        /// Session whose agent was interrupted.
        session_id: SessionId,
    },
    /// The agent exceeded its time or step budget.
    AgentTimedOut {
        /// Session whose agent timed out.
        session_id: SessionId,
    },
    /// An agent-level error was observed.
    AgentError {
        /// Session the error is associated with.
        session_id: SessionId,
        /// Human-readable error description.
        error: String,
    },
    /// A tool invocation is about to execute.
    PreTool {
        /// Session owning the invocation.
        session_id: SessionId,
        /// Assistant message requesting the invocation.
        message_id: MessageId,
        /// Client-generated invocation identifier.
        call_id: String,
        /// Tool name, e.g. `"read"`, `"shell"`.
        tool_name: String,
        /// Tool-specific argument payload.
        arguments: serde_json::Value,
    },
    /// A tool invocation finished executing.
    PostTool {
        /// Session owning the invocation.
        session_id: SessionId,
        /// Assistant message requesting the invocation.
        message_id: MessageId,
        /// Client-generated invocation identifier.
        call_id: String,
        /// Tool name, e.g. `"read"`, `"shell"`.
        tool_name: String,
        /// The result produced by the invocation.
        result: ToolResult,
    },
    /// The watchdog observed another consecutive step without progress.
    WatchdogTick {
        /// Session whose agent is being watched.
        session_id: SessionId,
        /// Number of consecutive steps taken so far.
        consecutive_steps: usize,
    },
}

// ---------------------------------------------------------------------------
// HookDecision
// ---------------------------------------------------------------------------

/// A handler's verdict on a [`HookEvent`].
///
/// Decisions are aggregated by [`HookRegistry::dispatch`]; the harness then
/// applies them in the order they were produced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HookDecision {
    /// Let the event proceed unchanged.
    Pass,
    /// Block a tool invocation, supplying a human-readable reason.
    BlockTool {
        /// Why the tool call was blocked.
        reason: String,
    },
    /// Replace the tool result with corrective feedback.
    ToolFeedback {
        /// Feedback delivered back to the agent.
        output: String,
    },
    /// Inject a synthetic message into the conversation.
    InjectMessage {
        /// Role the injected message is authored as.
        role: Role,
        /// Message content.
        content: String,
    },
    /// The watchdog slap: correct a runaway agent with a prompt.
    ///
    /// When `restart_turn` is `true`, the current turn is restarted so the
    /// corrective prompt is applied to a fresh step rather than to the
    /// already-winding-down turn.
    Slap {
        /// The corrective prompt delivered to the agent.
        corrective_prompt: String,
        /// Whether the current turn should be restarted afterwards.
        restart_turn: bool,
    },
}

// ---------------------------------------------------------------------------
// HookHandler
// ---------------------------------------------------------------------------

/// Object-safe handler that reacts to [`HookEvent`]s.
///
/// Implementors describe themselves via [`HookHandler::name`] and react in
/// [`HookHandler::handle`]. The trait is object-safe so heterogeneous
/// handlers can live in a single [`HookRegistry`].
pub trait HookHandler: Debug + Send + Sync {
    /// Human-readable handler name, used in logs and error reporting.
    fn name(&self) -> &str;

    /// Handle `event` and return the resulting decision.
    ///
    /// The returned future borrows both the handler and the event for the
    /// duration of the call.
    fn handle<'a>(
        &'a self,
        event: &'a HookEvent,
    ) -> BoxFuture<'a, Result<HookDecision, HookError>>;
}

// ---------------------------------------------------------------------------
// HookRegistry
// ---------------------------------------------------------------------------

/// Registry of [`HookHandler`]s that dispatches [`HookEvent`]s to every
/// registered handler in registration order.
///
/// Handlers are stored behind `Arc`, so a handler can be shared with other
/// subsystems (spawned tasks, the agent runner) while remaining registered
/// here.
#[derive(Clone, Debug, Default)]
pub struct HookRegistry {
    handlers: Vec<Arc<dyn HookHandler>>,
}

impl HookRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }

    /// Register `handler`.
    ///
    /// Handlers run in registration order, so registering later appends a
    /// lower-priority handler.
    pub fn register(&mut self, handler: Arc<dyn HookHandler>) {
        self.handlers.push(handler);
    }

    /// Borrow the registered handlers in registration order.
    pub fn handlers(&self) -> &[Arc<dyn HookHandler>] {
        &self.handlers
    }

    /// Whether no handler is registered.
    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }

    /// Number of registered handlers.
    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    /// Dispatch `event` to every registered handler, in registration order.
    ///
    /// Each handler is awaited in turn. A handler that returns
    /// [`HookDecision::Pass`] contributes nothing to the result; every other
    /// decision is collected and returned in the order it was produced, so
    /// every handler still observes the event.
    ///
    /// A handler returning [`HookError`] aborts the dispatch and the error
    /// is propagated to the caller; later handlers are not invoked.
    ///
    /// Blocking and slapping decisions are recorded and dispatch continues,
    /// so every handler still observes the event. The caller applies the
    /// highest-priority decision.
    pub async fn dispatch(&self, event: &HookEvent) -> Result<Vec<HookDecision>, HookError> {
        let mut decisions = Vec::new();

        for handler in &self.handlers {
            match handler.handle(event).await? {
                HookDecision::Pass => {}
                decision => decisions.push(decision),
            }
        }

        Ok(decisions)
    }
}

#[cfg(test)]
#[path = "hook_tests.rs"]
mod hook_tests;

#[cfg(test)]
#[path = "hook_serde_tests.rs"]
mod hook_serde_tests;
