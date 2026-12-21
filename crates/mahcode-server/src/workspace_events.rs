//! Publishing of workspace and synced-UI-state events (§4.1, §4.7) so every
//! connected client sees changes live.

use mahcode_core::SystemEvent;

use crate::AppState;
use crate::db_layouts::{LayoutDocument, UiStateDocument};
use crate::db_workspaces::WorkspaceRecord;

/// Publish `WorkspaceCreated` for a freshly inserted workspace.
pub(crate) fn publish_workspace_created(state: &AppState, record: &WorkspaceRecord) {
    let _ = state.event_bus.publish(SystemEvent::WorkspaceCreated {
        workspace: serde_json::to_value(record).unwrap_or_default(),
    });
}

/// Publish `WorkspaceUpdated` carrying the full, current record.
pub(crate) fn publish_workspace_updated(state: &AppState, record: &WorkspaceRecord) {
    let _ = state.event_bus.publish(SystemEvent::WorkspaceUpdated {
        workspace: serde_json::to_value(record).unwrap_or_default(),
    });
}

/// Publish `WorkspaceUpdated` for `workspace_id` after re-reading its row.
pub(crate) fn publish_workspace_updated_by_id(state: &AppState, workspace_id: &str) {
    if let Ok(Some(record)) = state.db.get_workspace(workspace_id) {
        publish_workspace_updated(state, &record);
    }
}

/// Publish `WorkspaceDeleted` for a removed workspace.
pub(crate) fn publish_workspace_deleted(state: &AppState, record: &WorkspaceRecord) {
    let _ = state.event_bus.publish(SystemEvent::WorkspaceDeleted {
        workspace_id: record.id.clone(),
        project_id: record.project_id.clone(),
    });
}

/// Publish `UiStateChanged` with the inline document.
pub(crate) fn publish_ui_state_changed(state: &AppState, doc: &UiStateDocument) {
    let _ = state.event_bus.publish(SystemEvent::UiStateChanged {
        revision: doc.revision,
        state: serde_json::to_value(doc).ok(),
    });
}

/// Publish `WorkspaceLayoutChanged` with the inline layout.
pub(crate) fn publish_layout_changed(state: &AppState, doc: &LayoutDocument) {
    let _ = state.event_bus.publish(SystemEvent::WorkspaceLayoutChanged {
        workspace_id: doc.workspace_id.clone(),
        revision: doc.revision,
        layout: doc.layout.clone(),
    });
}
