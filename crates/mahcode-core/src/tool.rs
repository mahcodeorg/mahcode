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
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{MessageId, SessionId, ToolCall, ToolResult};
use crate::process::ProcessHost;
use crate::tool_deferral::{OnDemandSettings, TOOL_CALL, TOOL_SEARCH};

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
    /// Tool needs approval to access a canonical path outside its workspace.
    #[error("permission required: {capability} access to {canonical_path}")]
    PermissionRequired {
        canonical_path: String,
        suggested_directory: String,
        capability: PermissionCapability,
    },
    /// The user denied access to a canonical path outside the workspace.
    #[error("permission denied: {capability} access to {canonical_path}")]
    PermissionDenied {
        canonical_path: String,
        capability: PermissionCapability,
    },
    #[error("internal error: {0}")]
    Internal(String),
}

/// Per-session tool/write approval mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PermissionMode {
    #[serde(rename = "ask")]
    Ask,
    #[serde(rename = "accept-edits")]
    AcceptEdits,
    #[serde(rename = "full-access")]
    #[default]
    FullAccess,
}

impl PermissionMode {
    /// Wire/SQL string representation (`ask` | `accept-edits` | `full-access`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::FullAccess => "full-access",
        }
    }

    /// Parse a stored or wire permission mode string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ask" => Some(Self::Ask),
            "accept-edits" => Some(Self::AcceptEdits),
            "full-access" => Some(Self::FullAccess),
            _ => None,
        }
    }

    /// Return the stricter of `self` and `other` (`ask` < `accept-edits` < `full-access`)
    /// so a child session can never be more permissive than its parent.
    pub fn restrict(self, other: Self) -> Self {
        match (self, other) {
            (Self::Ask, _) | (_, Self::Ask) => Self::Ask,
            (Self::AcceptEdits, _) | (_, Self::AcceptEdits) => Self::AcceptEdits,
            (Self::FullAccess, Self::FullAccess) => Self::FullAccess,
        }
    }
}

/// Filesystem capability requested when a tool targets a path outside its
/// active workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionCapability {
    /// Read or search filesystem content.
    Read,
    /// Create or modify filesystem content.
    Write,
    /// Create, change, delete or run a scheduled automation. Never covered
    /// by persistent grants: every request is approved once or denied.
    Automation,
    /// Execute a shell command. Never covered by persistent directory grants.
    Shell,
}

impl std::fmt::Display for PermissionCapability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Automation => "automation",
            Self::Shell => "shell",
        })
    }
}

/// User or policy decision returned by the host permission coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    /// Permit only the currently pending operation.
    AllowOnce,
    /// Permit the suggested directory and its descendants for this capability.
    AllowDirectory,
    /// Reject the currently pending operation.
    Deny,
}

/// Permission request emitted when a filesystem tool needs explicit approval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub session_id: SessionId,
    /// Session whose UI should display the permission question. For a
    /// subagent operation this is normally the parent session.
    pub prompt_session_id: SessionId,
    pub message_id: MessageId,
    pub call_id: String,
    pub workspace_root: PathBuf,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub canonical_target: PathBuf,
    pub suggested_directory: PathBuf,
    pub capability: PermissionCapability,
    /// True when the target is a protected basename such as `.env`; generic directory grants must not bypass it.
    #[serde(default)]
    pub protected_path: bool,
    /// Full human-readable description of a non-filesystem request (e.g. the
    /// automation being created) for the approval prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Host-provided permission coordinator. Implementations may pause the tool
/// call until the user decides and persist directory grants for later calls.
pub trait ToolPermissionService: Send + Sync {
    fn request_permission<'a>(
        &'a self,
        request: PermissionRequest,
        cancellation_flag: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Result<PermissionDecision, ToolError>>;
}

/// Persistent grant for a canonical directory and one filesystem capability.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PermissionGrant {
    pub canonical_directory: PathBuf,
    pub capability: PermissionCapability,
}

impl PermissionGrant {
    /// Returns whether this grant covers `target` using path-component
    /// containment. The supplied paths must already be canonicalized.
    /// True when the grant applies to `target` for `capability`. A write
    /// grant also covers reads; nothing else is implied.
    pub fn covers(&self, target: &Path, capability: PermissionCapability) -> bool {
        let capability_ok = self.capability == capability
            || (self.capability == PermissionCapability::Write && capability == PermissionCapability::Read);
        capability_ok && target.starts_with(&self.canonical_directory)
    }
}

// ---------------------------------------------------------------------------
// ToolContext
// ---------------------------------------------------------------------------

/// Execution context handed to every [`AsyncTool::execute`] call.
///
/// Carries the session and message identifiers, the working directory the
/// tool may operate within, and a shared cancellation flag the tool should
/// poll via [`ToolContext::is_cancelled`].
///
/// Cloning is cheap and shares the cancellation flag and host services.
#[derive(Clone)]
pub struct ToolContext {
    /// Session the invoking message belongs to.
    pub session_id: SessionId,
    /// Assistant message requesting the invocation.
    pub message_id: MessageId,
    /// Directory the tool is allowed to read and write.
    pub workspace_dir: PathBuf,
    /// Set to `true` to request cancellation of the in-flight execution.
    pub cancellation_flag: Arc<AtomicBool>,
    /// Host service for pausing out-of-workspace filesystem operations until
    /// the user or policy coordinator grants or denies access.
    pub permission_service: Option<Arc<dyn ToolPermissionService>>,
    /// Parent session that should receive permission prompts for work
    /// delegated from this context. `None` means prompt this context's session.
    pub permission_prompt_session_id: Option<SessionId>,
    /// Host registry for long-running background processes. `None` in tests
    /// and TUI-only harnesses, where tools keep their foreground behavior.
    pub process_host: Option<Arc<dyn ProcessHost>>,
    /// Effective permission mode for this turn.
    pub permission_mode: PermissionMode,
}

impl ToolContext {
    /// Construct a new context with cancellation not requested.
    #[allow(clippy::new_without_default)]
    pub fn new(session_id: SessionId, message_id: MessageId, workspace_dir: PathBuf) -> Self {
        Self {
            session_id,
            message_id,
            workspace_dir,
            cancellation_flag: Arc::new(AtomicBool::new(false)),
            permission_service: None,
            permission_prompt_session_id: None,
            process_host: None,
            permission_mode: PermissionMode::FullAccess,
        }
    }

    /// Set the effective permission mode for this execution context.
    pub fn with_permission_mode(mut self, mode: PermissionMode) -> Self {
        self.permission_mode = mode;
        self
    }

    /// Attach the host background-process registry.
    pub fn with_process_host(mut self, process_host: Arc<dyn ProcessHost>) -> Self {
        self.process_host = Some(process_host);
        self
    }

    /// Attach a host permission coordinator to this execution context.
    pub fn with_permission_service(
        mut self,
        permission_service: Arc<dyn ToolPermissionService>,
    ) -> Self {
        self.permission_service = Some(permission_service);
        self
    }

    /// Route permission prompts from delegated work to its parent session.
    pub fn with_permission_prompt_session_id(mut self, session_id: SessionId) -> Self {
        self.permission_prompt_session_id = Some(session_id);
        self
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
    on_demand: Option<OnDemandSettings>,
}

impl ToolRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
            on_demand: None,
        }
    }

    /// Load less used tools on demand when a runner takes this registry.
    pub fn set_on_demand(&mut self, settings: OnDemandSettings) {
        self.on_demand = Some(settings);
    }

    /// The on-demand settings, when enabled.
    pub fn on_demand(&self) -> Option<&OnDemandSettings> {
        self.on_demand.as_ref()
    }

    /// Remove and return a tool.
    pub fn remove(&mut self, name: &str) -> Option<Arc<dyn AsyncTool>> {
        self.tools.remove(name)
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

    /// Return the [`ToolDefinition`] of every registered tool, in a stable
    /// order (by name, the on-demand tools last) so that provider prompt
    /// caches survive from one request to the next.
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        let mut definitions: Vec<ToolDefinition> =
            self.tools.values().map(|tool| tool.definition()).collect();
        definitions.sort_by(|a, b| {
            let meta = |name: &str| name == TOOL_SEARCH || name == TOOL_CALL;
            (meta(&a.name), &a.name).cmp(&(meta(&b.name), &b.name))
        });
        definitions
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
