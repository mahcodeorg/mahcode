//! Unit tests for the `todo` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `todo.rs`.

use super::*;
use serde_json::json;

use mahcode_core::{MessageId, SessionId, ToolContext};

fn test_ctx() -> ToolContext {
    ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        std::env::temp_dir().join("mahcode-todo-tests"),
    )
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn todo_tool_name_description_and_schema() {
    let tool = TodoTool::default();
    assert_eq!(tool.name(), "todo");
    assert_eq!(
        tool.description(),
        "Maintains a structured checklist of tasks for the session. Tracks title, status (pending, in_progress, completed, cancelled), and formats markdown checklists."
    );
    assert_eq!(
        tool.parameters_schema(),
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
    );
}

// ---------------------------------------------------------------------------
// TodoStatus
// ---------------------------------------------------------------------------

#[test]
fn todo_status_display() {
    assert_eq!(TodoStatus::Pending.to_string(), "[ ]");
    assert_eq!(TodoStatus::InProgress.to_string(), "[-]");
    assert_eq!(TodoStatus::Completed.to_string(), "[x]");
    assert_eq!(TodoStatus::Cancelled.to_string(), "[c]");
}

// ---------------------------------------------------------------------------
// TodoStore
// ---------------------------------------------------------------------------

#[tokio::test]
async fn todo_store_add_assigns_incrementing_ids() {
    let store = TodoStore::new();
    let id1 = store.add("First".to_string()).await;
    let id2 = store.add("Second".to_string()).await;
    assert_eq!(id1, 1);
    assert_eq!(id2, 2);

    let items = store.list().await;
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, 1);
    assert_eq!(items[0].title, "First");
    assert_eq!(items[0].status, TodoStatus::Pending);
    assert_eq!(items[1].id, 2);
    assert_eq!(items[1].title, "Second");
}

#[tokio::test]
async fn todo_store_update_title_and_status() {
    let store = TodoStore::new();
    let id = store.add("Draft".to_string()).await;
    store
        .update(id, Some("Final".to_string()), Some(TodoStatus::Completed))
        .await
        .expect("update should succeed");

    let items = store.list().await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Final");
    assert_eq!(items[0].status, TodoStatus::Completed);
}

#[tokio::test]
async fn todo_store_update_partial_fields_leave_others_untouched() {
    let store = TodoStore::new();
    let id = store.add("Keep title".to_string()).await;
    store
        .update(id, None, Some(TodoStatus::InProgress))
        .await
        .expect("update should succeed");

    let items = store.list().await;
    assert_eq!(items[0].title, "Keep title");
    assert_eq!(items[0].status, TodoStatus::InProgress);
}

#[tokio::test]
async fn todo_store_update_unknown_id_returns_error() {
    let store = TodoStore::new();
    let result = store.update(42, Some("x".to_string()), None).await;
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("id 42"));
}

#[tokio::test]
async fn todo_store_clear_removes_all_tasks() {
    let store = TodoStore::new();
    store.add("A".to_string()).await;
    store.add("B".to_string()).await;
    store.clear().await;
    let items = store.list().await;
    assert!(items.is_empty());
    assert_eq!(store.format_markdown().await, "No tasks.");
}

// ---------------------------------------------------------------------------
// TodoTool end-to-end
// ---------------------------------------------------------------------------

#[tokio::test]
async fn todo_add_returns_updated_checklist_with_ids() {
    let tool = TodoTool::default();
    let ctx = test_ctx();

    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "action": "add", "title": "Write docs" }),
        )
        .await
        .expect("add should succeed");
    assert!(!result.is_error);
    assert_eq!(result.output, "[ ] 1 Write docs");

    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "action": "add", "title": "Implement feature" }),
        )
        .await
        .expect("add should succeed");
    assert_eq!(result.output, "[ ] 1 Write docs\n[ ] 2 Implement feature");
}

#[tokio::test]
async fn todo_add_honors_initial_status() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "action": "add", "title": "Already complete", "status": "completed" }),
        )
        .await
        .expect("add with initial status should succeed");

    assert_eq!(result.output, "[x] 1 Already complete");
}

#[tokio::test]
async fn todo_update_cycles_through_statuses() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    tool.execute(&ctx, "call-1", json!({ "action": "add", "title": "Task" }))
        .await
        .expect("add");

    tool.execute(
        &ctx,
        "call-2",
        json!({ "action": "update", "id": 1, "status": "in_progress" }),
    )
    .await
    .expect("update");
    let output = tool
        .execute(&ctx, "call-3", json!({ "action": "list" }))
        .await
        .expect("list")
        .output;
    assert!(output.contains("[-] 1 Task"));

    tool.execute(
        &ctx,
        "call-4",
        json!({ "action": "update", "id": 1, "status": "completed" }),
    )
    .await
    .expect("update");
    let output = tool
        .execute(&ctx, "call-5", json!({ "action": "list" }))
        .await
        .expect("list")
        .output;
    assert!(output.contains("[x] 1 Task"));

    tool.execute(
        &ctx,
        "call-6",
        json!({ "action": "update", "id": 1, "status": "cancelled" }),
    )
    .await
    .expect("update");
    let output = tool
        .execute(&ctx, "call-7", json!({ "action": "list" }))
        .await
        .expect("list")
        .output;
    assert!(output.contains("[c] 1 Task"));
}

#[tokio::test]
async fn todo_update_title() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    tool.execute(
        &ctx,
        "call-1",
        json!({ "action": "add", "title": "Old title" }),
    )
    .await
    .expect("add");
    tool.execute(
        &ctx,
        "call-2",
        json!({ "action": "update", "id": 1, "title": "New title" }),
    )
    .await
    .expect("update");
    let output = tool
        .execute(&ctx, "call-3", json!({ "action": "list" }))
        .await
        .expect("list")
        .output;
    assert!(output.contains("[ ] 1 New title"));
    assert!(!output.contains("Old title"));
}

#[tokio::test]
async fn todo_clear_removes_all_tasks() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    tool.execute(&ctx, "call-1", json!({ "action": "add", "title": "A" }))
        .await
        .expect("add");
    tool.execute(&ctx, "call-2", json!({ "action": "add", "title": "B" }))
        .await
        .expect("add");

    let result = tool
        .execute(&ctx, "call-3", json!({ "action": "clear" }))
        .await
        .expect("clear should succeed");
    assert!(!result.is_error);
    assert_eq!(result.output, "Checklist cleared.");

    let output = tool
        .execute(&ctx, "call-4", json!({ "action": "list" }))
        .await
        .expect("list")
        .output;
    assert_eq!(output, "No tasks.");
}

#[tokio::test]
async fn todo_update_invalid_id_returns_error() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "action": "update", "id": 999, "status": "completed" }),
        )
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "unknown id must be rejected: {result:?}"
    );
}

#[tokio::test]
async fn todo_add_requires_title() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(&ctx, "call-1", json!({ "action": "add" }))
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "missing title must be rejected: {result:?}"
    );
}

#[tokio::test]
async fn todo_update_requires_id() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "action": "update", "status": "completed" }),
        )
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "missing id must be rejected: {result:?}"
    );
}

#[tokio::test]
async fn todo_unknown_action_is_rejected() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(&ctx, "call-1", json!({ "action": "delete" }))
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "unknown action must be rejected: {result:?}"
    );
}

#[tokio::test]
async fn todo_invalid_status_is_rejected() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    tool.execute(&ctx, "call-1", json!({ "action": "add", "title": "Task" }))
        .await
        .expect("add");
    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "action": "update", "id": 1, "status": "done" }),
        )
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(_))),
        "invalid status must be rejected: {result:?}"
    );
}

#[tokio::test]
async fn todo_add_rejects_invalid_initial_status_without_adding_item() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "action": "add", "title": "Task", "status": "done" }),
        )
        .await;
    assert!(
        matches!(result, Err(mahcode_core::ToolError::InvalidArguments(ref message)) if message.contains("expected one of pending, in_progress, completed, cancelled")),
        "invalid initial status must be rejected with accepted values: {result:?}"
    );

    let listed = tool
        .execute(&ctx, "call-2", json!({ "action": "list" }))
        .await
        .expect("list should succeed");
    assert_eq!(listed.output, "No tasks.");
}

#[tokio::test]
async fn todo_honours_cancellation() {
    let tool = TodoTool::default();
    let ctx = test_ctx();
    ctx.cancel();
    let result = tool
        .execute(&ctx, "call-1", json!({ "action": "list" }))
        .await;
    assert_eq!(result, Err(mahcode_core::ToolError::Cancelled));
}
