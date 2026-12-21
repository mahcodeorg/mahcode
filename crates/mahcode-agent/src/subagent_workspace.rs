//! `workspace` option for background subagents.
//!
//! The agent crate does not know about workspaces; the host supplies a
//! [`ChildWorkspaceProvisioner`] that creates or resolves the workspace and
//! records where the child session lives. Foreground children always run in
//! the parent's working directory.

use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::SessionId;
use mahcode_core::tool::{BoxFuture, ToolError};

/// Where a background child should run, as requested by the `workspace` argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildWorkspaceTarget {
    /// Create a fresh managed workspace (worktree) for the child.
    New,
    /// Use an existing workspace of the parent's project.
    Existing(String),
}

/// Request handed to the host to provision a child workspace.
#[derive(Debug, Clone)]
pub struct ChildWorkspaceRequest {
    /// Session that spawns the child (lineage: `created_by_session_id`).
    pub parent_session_id: SessionId,
    /// Human-readable child label; the host derives the workspace name from it.
    pub display_name: String,
    pub target: ChildWorkspaceTarget,
}

/// A provisioned workspace the child runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildWorkspace {
    pub workspace_id: String,
    pub path: PathBuf,
}

/// Host hook that creates/resolves child workspaces.
pub trait ChildWorkspaceProvisioner: Send + Sync {
    /// Create or resolve the workspace for a child about to be spawned.
    fn provision(
        &self,
        request: ChildWorkspaceRequest,
    ) -> BoxFuture<'_, Result<ChildWorkspace, String>>;

    /// Record that the (already persisted) child session lives in `workspace`.
    fn place_child(
        &self,
        child_session_id: SessionId,
        workspace: &ChildWorkspace,
    ) -> Result<(), String>;
}

/// Parse the `workspace` argument: absent/`"current"` -> `None`.
pub fn parse_target(
    value: Option<&serde_json::Value>,
) -> Result<Option<ChildWorkspaceTarget>, ToolError> {
    use serde_json::Value;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s == "current" => Ok(None),
        Some(Value::String(s)) if s == "new" => Ok(Some(ChildWorkspaceTarget::New)),
        Some(Value::Object(map)) => match map.get("id").and_then(Value::as_str) {
            Some(id) if !id.trim().is_empty() => {
                Ok(Some(ChildWorkspaceTarget::Existing(id.trim().to_string())))
            }
            _ => Err(ToolError::InvalidArguments(
                "workspace object requires a non-empty string `id`".to_string(),
            )),
        },
        Some(_) => Err(ToolError::InvalidArguments(
            "workspace must be \"current\", \"new\" or {\"id\": \"<workspace id>\"}".to_string(),
        )),
    }
}

/// Resolve the requested child workspace. Returns `None` for `current`.
pub(crate) async fn provision(
    provisioner: Option<&Arc<dyn ChildWorkspaceProvisioner>>,
    workspace_arg: Option<&serde_json::Value>,
    background_local: bool,
    parent_session_id: SessionId,
    display_name: &str,
) -> Result<Option<ChildWorkspace>, ToolError> {
    let Some(target) = parse_target(workspace_arg)? else {
        return Ok(None);
    };
    if !background_local {
        return Err(ToolError::InvalidArguments(
            "`workspace` is only supported for background subagents on a local model; foreground children run in the parent's directory".to_string(),
        ));
    }
    let provisioner = provisioner.ok_or_else(|| {
        ToolError::InvalidArguments("workspaces are not available in this host".to_string())
    })?;
    provisioner
        .provision(ChildWorkspaceRequest {
            parent_session_id,
            display_name: display_name.to_string(),
            target,
        })
        .await
        .map(Some)
        .map_err(ToolError::ExecutionFailed)
}
