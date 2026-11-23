//! OpenCode-equivalent `todo` tool.
//!
//! Maintains a structured checklist of tasks for the session. Tracks title,
//! status (pending, in_progress, completed, cancelled), and formats markdown
//! checklists.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::RwLock;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// TodoStatus
// ---------------------------------------------------------------------------

/// Status of a [`TodoItem`].
///
/// Serializes to snake_case JSON strings: `"pending"`, `"in_progress"`,
/// `"completed"`, `"cancelled"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

impl std::fmt::Display for TodoStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TodoStatus::Pending => write!(f, "[ ]"),
            TodoStatus::InProgress => write!(f, "[-]"),
            TodoStatus::Completed => write!(f, "[x]"),
            TodoStatus::Cancelled => write!(f, "[c]"),
        }
    }
}

impl TodoStatus {
    /// Parse a snake_case status string into a [`TodoStatus`].
    fn from_str(s: &str) -> Result<TodoStatus, String> {
        match s {
            "pending" => Ok(TodoStatus::Pending),
            "in_progress" => Ok(TodoStatus::InProgress),
            "completed" => Ok(TodoStatus::Completed),
            "cancelled" => Ok(TodoStatus::Cancelled),
            other => Err(format!(
                "unknown status `{other}`: expected one of pending, in_progress, completed, cancelled"
            )),
        }
    }
}

// ---------------------------------------------------------------------------
// TodoItem
// ---------------------------------------------------------------------------

/// A single checklist entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    /// Monotonically increasing identifier assigned on `add`.
    pub id: usize,
    /// Human-readable task title.
    pub title: String,
    /// Current completion status.
    pub status: TodoStatus,
}

// ---------------------------------------------------------------------------
// TodoArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`TodoTool`].
#[derive(Debug, Deserialize)]
pub struct TodoArgs {
    /// The action to perform: `list`, `add`, `update`, or `clear`.
    pub action: String,
    /// Task ID for `update`.
    pub id: Option<usize>,
    /// Title for `add` or `update`.
    pub title: Option<String>,
    /// Initial status for `add` or replacement status for `update`.
    pub status: Option<String>,
}

// ---------------------------------------------------------------------------
// TodoStore
// ---------------------------------------------------------------------------

/// Thread-safe storage for a session's todo checklist.
///
/// Internally wrapped in `Arc<tokio::sync::RwLock<Vec<TodoItem>>>` so the
/// store can be shared across tool invocations and cloned cheaply.
#[derive(Debug, Default, Clone)]
pub struct TodoStore {
    items: Arc<RwLock<Vec<TodoItem>>>,
}

impl TodoStore {
    /// Create a new, empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a pending task, returning its newly assigned `id`.
    pub async fn add(&self, title: String) -> usize {
        self.add_with_status(title, TodoStatus::Pending).await
    }

    /// Add a task with an explicit initial status.
    pub async fn add_with_status(&self, title: String, status: TodoStatus) -> usize {
        let mut items = self.items.write().await;
        let id = items.iter().map(|item| item.id).max().unwrap_or(0) + 1;
        items.push(TodoItem { id, title, status });
        id
    }

    /// Update the task with `id`. `title`/`status` fields that are `None` are
    /// left untouched. Returns an error when no task matches `id`.
    pub async fn update(
        &self,
        id: usize,
        title: Option<String>,
        status: Option<TodoStatus>,
    ) -> Result<(), String> {
        let mut items = self.items.write().await;
        let Some(item) = items.iter_mut().find(|item| item.id == id) else {
            return Err(format!("no todo item with id {id}"));
        };
        if let Some(title) = title {
            item.title = title;
        }
        if let Some(status) = status {
            item.status = status;
        }
        Ok(())
    }

    /// Return a snapshot of all tasks, oldest first.
    pub async fn list(&self) -> Vec<TodoItem> {
        self.items.read().await.clone()
    }

    /// Remove all tasks.
    pub async fn clear(&self) {
        self.items.write().await.clear();
    }

    /// Render the checklist as a markdown checklist, one line per task:
    /// `[ ] 1 Buy milk`.
    pub async fn format_markdown(&self) -> String {
        let items = self.items.read().await;
        if items.is_empty() {
            return "No tasks.".to_string();
        }
        items
            .iter()
            .map(|item| format!("{} {} {}", item.status, item.id, item.title))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

// ---------------------------------------------------------------------------
// TodoTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `todo` tool.
///
/// Maintains a structured checklist of tasks for the session. Tracks title,
/// status (pending, in_progress, completed, cancelled), and formats markdown
/// checklists.
#[derive(Debug, Default, Clone)]
pub struct TodoTool {
    store: TodoStore,
}

impl AsyncTool for TodoTool {
    fn name(&self) -> &str {
        "todo"
    }

    fn description(&self) -> &str {
        "Maintains a structured checklist of tasks for the session. Tracks title, status (pending, in_progress, completed, cancelled), and formats markdown checklists."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "description": "The todo action to perform.",
                    "enum": ["list", "add", "update", "clear"],
                },
                "id": {
                    "type": "integer",
                    "description": "Task ID for update.",
                },
                "title": {
                    "type": "string",
                    "description": "Title for add or update.",
                },
                "status": {
                    "type": "string",
                    "description": "Initial status for add (defaults to pending), or replacement status for update.",
                    "enum": ["pending", "in_progress", "completed", "cancelled"],
                },
            },
            "required": ["action"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let args: TodoArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse todo arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let output = match args.action.as_str() {
                "add" => {
                    let title = args.title.ok_or_else(|| {
                        ToolError::InvalidArguments(
                            "`title` is required for action `add`".to_string(),
                        )
                    })?;
                    let status = args
                        .status
                        .as_deref()
                        .map(TodoStatus::from_str)
                        .transpose()
                        .map_err(ToolError::InvalidArguments)?
                        .unwrap_or(TodoStatus::Pending);
                    self.store.add_with_status(title, status).await;
                    self.store.format_markdown().await
                }
                "update" => {
                    let id = args.id.ok_or_else(|| {
                        ToolError::InvalidArguments(
                            "`id` is required for action `update`".to_string(),
                        )
                    })?;
                    let status = args
                        .status
                        .as_deref()
                        .map(TodoStatus::from_str)
                        .transpose()
                        .map_err(ToolError::InvalidArguments)?;
                    self.store
                        .update(id, args.title, status)
                        .await
                        .map_err(ToolError::InvalidArguments)?;
                    self.store.format_markdown().await
                }
                "list" => self.store.format_markdown().await,
                "clear" => {
                    self.store.clear().await;
                    "Checklist cleared.".to_string()
                }
                other => {
                    return Err(ToolError::InvalidArguments(format!(
                        "unknown action `{other}`: expected one of list, add, update, clear"
                    )));
                }
            };

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[cfg(test)]
#[path = "todo_tests.rs"]
mod todo_tests;
