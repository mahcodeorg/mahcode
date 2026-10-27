//! Asynchronous tool trait, execution context, and tool registry.
//!
//! Unit 1.4 of `mahcode-core` Phase 1.
//!
//! [`AsyncTool`] is object-safe so [`ToolRegistry`] can store
//! `Arc<dyn AsyncTool>` and dispatch dynamically by name. [`ToolContext`]
//! carries the session and message identifiers, the workspace directory, and
//! the cancellation flag that flow into every tool invocation.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{MessageId, SessionId, ToolCall, ToolResult};

// ---------------------------------------------------------------------------
// ToolError
// ---------------------------------------------------------------------------

/// Errors raised by tool execution or registry lookup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Error)]
pub enum ToolError {
    #[error("invalid tool arguments: {0}")]
    InvalidArguments(String),
    #[error("tool execution failed: {0}")]
    ExecutionFailed(String),
    #[error("tool not found: {0}")]
    NotFound(String),
    #[error("tool execution cancelled")]
    Cancelled,
    #[error("internal error: {0}")]
    Internal(String),
}

// ---------------------------------------------------------------------------
// ToolContext
// ---------------------------------------------------------------------------

/// Execution context handed to every [`AsyncTool::execute`] call.
///
/// Carries the session and message identifiers, the working directory the
/// tool may operate within, and a shared cancellation flag the tool should
/// poll via [`ToolContext::is_cancelled`].
pub struct ToolContext {
    /// Session the invoking message belongs to.
    pub session_id: SessionId,
    /// Assistant message requesting the invocation.
    pub message_id: MessageId,
    /// Directory the tool is allowed to read and write.
    pub workspace_dir: PathBuf,
    /// Set to `true` to request cancellation of the in-flight execution.
    pub cancellation_flag: Arc<AtomicBool>,
}

impl ToolContext {
    /// Construct a new context with cancellation not requested.
    #[allow(clippy::new_without_default)]
    pub fn new(
        session_id: SessionId,
        message_id: MessageId,
        workspace_dir: PathBuf,
    ) -> Self {
        Self {
            session_id,
            message_id,
            workspace_dir,
            cancellation_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Returns `true` when cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancellation_flag.load(Ordering::Relaxed)
    }

    /// Request cancellation of the in-flight tool execution.
    pub fn cancel(&self) {
        self.cancellation_flag.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// ToolDefinition
// ---------------------------------------------------------------------------

/// Machine-readable description of a tool and its JSON schema parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    /// Tool name, e.g. `"read"`, `"grep"`.
    pub name: String,
    /// Human-readable description of what the tool does.
    pub description: String,
    /// JSON Schema object describing the tool's input parameters.
    pub parameters: serde_json::Value,
}

// ---------------------------------------------------------------------------
// BoxFuture
// ---------------------------------------------------------------------------

/// Boxed, `Send` future returned by [`AsyncTool::execute`].
///
/// The lifetime is bound to `&self` so the future may borrow the tool and
/// the [`ToolContext`] for the duration of the call.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// ---------------------------------------------------------------------------
// AsyncTool
// ---------------------------------------------------------------------------

/// Asynchronous tool interface, object-safe for dynamic dispatch.
///
/// Implementors describe themselves via `name`, `description`, and
/// `parameters_schema`, then perform work in `execute`.
///
/// Implementors must be `Send + Sync` so that [`Arc<dyn AsyncTool>`] can be
/// moved and shared across thread boundaries (e.g. into a
/// [`tokio::spawn`]ed subagent child runner).
pub trait AsyncTool: Send + Sync {
    /// Tool name, e.g. `"read"`, `"write"`, `"grep"`.
    fn name(&self) -> &str;

    /// Human-readable description of what the tool does.
    fn description(&self) -> &str;

    /// JSON Schema object describing accepted parameters.
    fn parameters_schema(&self) -> serde_json::Value;

    /// Convenience composition of the other three into a [`ToolDefinition`].
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: self.name().to_string(),
            description: self.description().to_string(),
            parameters: self.parameters_schema(),
        }
    }

    /// Execute the tool asynchronously.
    ///
    /// `call_id` is echoed in the returned [`ToolResult`]. The tool should
    /// poll [`ToolContext::is_cancelled`] and return [`ToolError::Cancelled`]
    /// when it is set.
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>>;
}

// ---------------------------------------------------------------------------
// ToolRegistry
// ---------------------------------------------------------------------------

/// In-memory registry of tools keyed by name.
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn AsyncTool>>,
}

impl ToolRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
        }
    }

    /// Register a tool, keyed by its [`AsyncTool::name`].
    pub fn register(&mut self, tool: Arc<dyn AsyncTool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    /// Look up a registered tool by name.
    pub fn get(&self, name: &str) -> Option<Arc<dyn AsyncTool>> {
        self.tools.get(name).map(Arc::clone)
    }

    /// Returns `true` when `name` is registered.
    pub fn has(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    /// Return all registered tools.
    pub fn list(&self) -> Vec<Arc<dyn AsyncTool>> {
        self.tools.values().map(Arc::clone).collect()
    }

    /// Return the [`ToolDefinition`] of every registered tool.
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools
            .values()
            .map(|tool| tool.definition())
            .collect()
    }

    /// Execute a [`ToolCall`] through the registered tool.
    ///
    /// Returns [`ToolError::NotFound`] when no tool is registered under
    /// `call.name`, [`ToolError::Cancelled`] when `ctx` is already
    /// cancelled, otherwise the tool's own [`ToolResult`].
    pub async fn execute(
        &self,
        ctx: &ToolContext,
        call: &ToolCall,
    ) -> Result<ToolResult, ToolError> {
        if !self.has(&call.name) {
            return Err(ToolError::NotFound(call.name.clone()));
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let tool = self
            .tools
            .get(&call.name)
            .expect("tool present; checked by has() above");
        tool.execute(ctx, &call.id, call.arguments.clone()).await
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ToolRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.tools.keys()).finish()
    }
}

#[cfg(test)]
#[path = "tool_tests.rs"]
mod tool_tests;
