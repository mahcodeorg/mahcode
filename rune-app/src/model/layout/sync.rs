//! Debounced persistence and conflict-rebase sync for workspace layouts (`frontend/src/layout/sync.ts`).

use std::collections::HashSet;

use super::ops::{
    NewIds, close_focused_op, close_session_op, open_session_op, replace_preview_session_op,
    split_focused_op, split_tab_op,
};
use super::{
    BranchStep, LayoutDocument, PutLayoutRequest, SplitDir, WorkspaceLayout, activate_tab,
    close_tab, create_default_session_layout, create_empty_layout, focus_group, move_tab,
    set_split_ratio,
};
use crate::model::api::Client;

pub const SYNC_DEBOUNCE_SECS: f64 = 0.3;
const MAX_FLUSH_RETRIES: u32 = 5;

/// Pure replayable layout operation for 409 `revision_conflict` rebasing.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutSyncOp {
    OpenSession {
        session_id: String,
        tab_id: String,
        group_id: String,
        split: bool,
        target_group_id: Option<String>,
        now_ms: u64,
    },
    ReplacePreviewSession {
        session_id: String,
        tab_id: String,
        group_id: String,
        split: bool,
        target_group_id: Option<String>,
        pinned_session_ids: HashSet<String>,
        now_ms: u64,
    },
    ActivateTab {
        group_id: String,
        tab_id: String,
    },
    FocusGroup {
        group_id: String,
    },
    CloseTab {
        tab_id: String,
    },
    CloseFocused,
    CloseSession {
        session_id: String,
    },
    MoveTab {
        tab_id: String,
        target_group_id: String,
        index: Option<usize>,
    },
    SplitFocused {
        dir: SplitDir,
        group_id: String,
    },
    SplitTab {
        tab_id: String,
        dir: SplitDir,
        group_id: String,
    },
    SetSplitRatio {
        path: Vec<BranchStep>,
        ratio: f64,
    },
}

impl LayoutSyncOp {
    pub fn apply(&self, layout: WorkspaceLayout) -> WorkspaceLayout {
        match self {
            LayoutSyncOp::OpenSession {
                session_id,
                tab_id,
                group_id,
                split,
                target_group_id,
                now_ms,
            } => open_session_op(
                layout,
                session_id,
                NewIds::new(tab_id.clone(), group_id.clone()),
                *split,
                target_group_id.as_deref(),
                *now_ms,
            ),
            LayoutSyncOp::ReplacePreviewSession {
                session_id,
                tab_id,
                group_id,
                split,
                target_group_id,
                pinned_session_ids,
                now_ms,
            } => replace_preview_session_op(
                layout,
                session_id,
                NewIds::new(tab_id.clone(), group_id.clone()),
                *split,
                target_group_id.as_deref(),
                Some(pinned_session_ids),
                *now_ms,
            ),
            LayoutSyncOp::ActivateTab { group_id, tab_id } => {
                activate_tab(layout, group_id, tab_id)
            }
            LayoutSyncOp::FocusGroup { group_id } => focus_group(layout, group_id),
            LayoutSyncOp::CloseTab { tab_id } => close_tab(layout, tab_id),
            LayoutSyncOp::CloseFocused => close_focused_op(layout),
            LayoutSyncOp::CloseSession { session_id } => close_session_op(layout, session_id),
            LayoutSyncOp::MoveTab {
                tab_id,
                target_group_id,
                index,
            } => move_tab(layout, tab_id, target_group_id, *index),
            LayoutSyncOp::SplitFocused { dir, group_id } => {
                split_focused_op(layout, *dir, group_id)
            }
            LayoutSyncOp::SplitTab {
                tab_id,
                dir,
                group_id,
            } => split_tab_op(layout, tab_id, *dir, group_id),
            LayoutSyncOp::SetSplitRatio { path, ratio } => set_split_ratio(layout, path, *ratio),
        }
    }
}

pub fn apply_sync_ops(base: Option<WorkspaceLayout>, ops: &[LayoutSyncOp]) -> WorkspaceLayout {
    let mut current = base.unwrap_or_else(|| create_empty_layout("group-1"));
    for op in ops {
        current = op.apply(current);
    }
    current
}

/// Anchors the layout to the active workspace while a foreign session opened as a tab
/// inside that layout is focused (`frontend/src/workspace/layoutAnchor.ts`).
pub fn resolve_layout_workspace_id(
    anchor: Option<&str>,
    active_session_id: Option<&str>,
    active_session_workspace_id: Option<&str>,
    anchor_layout_session_ids: &HashSet<String>,
) -> Option<String> {
    let own = active_session_workspace_id;
    let Some(active_id) = active_session_id else {
        return anchor.or(own).map(str::to_owned);
    };
    let Some(anchor_id) = anchor else {
        return own.map(str::to_owned);
    };
    let Some(own_id) = own else {
        return Some(anchor_id.to_owned());
    };
    if own_id == anchor_id {
        return Some(anchor_id.to_owned());
    }
    if anchor_layout_session_ids.contains(active_id) {
        Some(anchor_id.to_owned())
    } else {
        Some(own_id.to_owned())
    }
}

/// `GET /api/workspaces/{id}/layout`.
pub fn get_workspace_layout(client: &Client, workspace_id: &str) -> Result<LayoutDocument, String> {
    let path = format!("/api/workspaces/{workspace_id}/layout");
    let (body, _) = client.get(&path)?;
    serde_json::from_str(&body).map_err(|e| format!("unexpected workspace layout response: {e}"))
}

/// `PUT /api/workspaces/{id}/layout`.
/// Returns `Ok(Ok(doc))` on 2xx, `Ok(Err(current))` on 409 `revision_conflict`, or `Err`.
pub fn put_workspace_layout(
    client: &Client,
    workspace_id: &str,
    req: &PutLayoutRequest,
) -> Result<Result<LayoutDocument, LayoutDocument>, String> {
    let path = format!("/api/workspaces/{workspace_id}/layout");
    let payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    let (status, body) = client.put_json(&path, &payload)?;
    if (200..300).contains(&status) {
        let doc = serde_json::from_str::<LayoutDocument>(&body)
            .map_err(|e| format!("unexpected workspace layout response: {e}"))?;
        return Ok(Ok(doc));
    }
    if status == 409
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&body)
        && val.get("error").and_then(|v| v.as_str()) == Some("revision_conflict")
        && let Some(current) = val.get("current").cloned()
        && let Ok(doc) = serde_json::from_value::<LayoutDocument>(current)
    {
        return Ok(Err(doc));
    }
    let msg = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .or_else(|| v.get("error"))
                .and_then(|s| s.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("The daemon answered {status}"));
    Err(msg)
}

#[derive(Debug, Default)]
pub struct LayoutSync {
    pub workspace_id: Option<String>,
    pub revision: u64,
    pub ready: bool,
    pub dirty: bool,
    pub pending_ops: Vec<LayoutSyncOp>,
    pub in_flight_ops: Vec<LayoutSyncOp>,
    pub in_flight_layout: Option<WorkspaceLayout>,
    pub get_seq: u64,
    pub put_seq: u64,
    pub in_flight_put: Option<(u64, u64)>,
    pub retried_conflict: bool,
    pub debounce_due: Option<f64>,
    pub failures: u32,
}

#[derive(Debug, PartialEq)]
pub enum PutOutcome {
    Ignored,
    Saved(Option<WorkspaceLayout>),
    RetryConflict {
        workspace_id: String,
        seq: u64,
        request: Box<PutLayoutRequest>,
        rebased: WorkspaceLayout,
    },
    Failed,
}

impl LayoutSync {
    pub fn reset(&mut self) {
        self.workspace_id = None;
        self.revision = 0;
        self.ready = false;
        self.dirty = false;
        self.pending_ops.clear();
        self.in_flight_ops.clear();
        self.in_flight_layout = None;
        self.get_seq = self.get_seq.wrapping_add(1);
        self.put_seq = self.put_seq.wrapping_add(1);
        self.in_flight_put = None;
        self.retried_conflict = false;
        self.debounce_due = None;
        self.failures = 0;
    }

    /// Switches to `workspace_id` if different. Returns `Some((ws_id, get_seq))` when a `GET` is needed.
    pub fn ensure_workspace(&mut self, workspace_id: Option<&str>) -> Option<(String, u64)> {
        if self.workspace_id.as_deref() == workspace_id {
            return None;
        }
        self.workspace_id = workspace_id.map(str::to_owned);
        self.revision = 0;
        self.ready = false;
        self.dirty = false;
        self.pending_ops.clear();
        self.in_flight_ops.clear();
        self.in_flight_layout = None;
        self.in_flight_put = None;
        self.retried_conflict = false;
        self.debounce_due = None;
        self.failures = 0;
        self.get_seq = self.get_seq.wrapping_add(1);
        workspace_id.map(|id| (id.to_owned(), self.get_seq))
    }

    pub fn apply_get_reply(
        &mut self,
        workspace_id: &str,
        seq: u64,
        result: Result<LayoutDocument, String>,
        fallback_session: Option<&str>,
        now_ms: u64,
        clock: f64,
    ) -> Option<WorkspaceLayout> {
        if self.workspace_id.as_deref() != Some(workspace_id) || seq != self.get_seq {
            return None;
        }
        let Ok(doc) = result else {
            return None;
        };
        self.revision = doc.revision;
        self.ready = true;
        if let Some(layout) = doc.layout {
            let next = if self.dirty && !self.pending_ops.is_empty() {
                apply_sync_ops(Some(layout), &self.pending_ops)
            } else {
                layout
            };
            return Some(next);
        }
        let default_layout = if let Some(sid) = fallback_session {
            create_default_session_layout(sid, &format!("tab-{sid}"), "group-1", now_ms)
        } else {
            create_empty_layout("group-1")
        };
        if fallback_session.is_some() {
            self.dirty = true;
            self.debounce_due = Some(clock + SYNC_DEBOUNCE_SECS);
        }
        Some(default_layout)
    }

    pub fn record_op(&mut self, op: LayoutSyncOp, clock: f64) {
        if !self.ready {
            return;
        }
        self.pending_ops.push(op);
        self.dirty = true;
        self.debounce_due = Some(clock + SYNC_DEBOUNCE_SECS);
    }

    pub fn poll_flush(
        &mut self,
        clock: f64,
        layout: Option<&WorkspaceLayout>,
    ) -> Option<(String, u64, PutLayoutRequest)> {
        let due = self.debounce_due?;
        if !self.dirty {
            self.debounce_due = None;
            return None;
        }
        if clock < due || self.in_flight_put.is_some() {
            return None;
        }
        let Some(ws_id) = self.workspace_id.as_ref().cloned() else {
            self.debounce_due = None;
            return None;
        };
        let Some(layout) = layout.cloned() else {
            self.debounce_due = None;
            return None;
        };
        self.debounce_due = None;
        self.dirty = false;
        self.in_flight_ops = std::mem::take(&mut self.pending_ops);
        self.in_flight_layout = Some(layout.clone());
        self.put_seq = self.put_seq.wrapping_add(1);
        self.retried_conflict = false;
        self.in_flight_put = Some((self.put_seq, self.revision));
        Some((
            ws_id,
            self.put_seq,
            PutLayoutRequest {
                base_revision: self.revision,
                layout,
            },
        ))
    }

    /// Flushes any pending dirty layout immediately (used before switching workspaces).
    pub fn flush_now(
        &mut self,
        layout: Option<&WorkspaceLayout>,
    ) -> Option<(String, u64, PutLayoutRequest)> {
        if !self.dirty {
            return None;
        }
        // A save still on its way moves the server one revision on.
        if let Some((_, sent_rev)) = self.in_flight_put.take() {
            self.revision = self.revision.max(sent_rev) + 1;
        }
        self.debounce_due = Some(0.0);
        self.poll_flush(0.0, layout)
    }

    pub fn apply_put_reply(
        &mut self,
        workspace_id: &str,
        seq: u64,
        result: Result<Result<LayoutDocument, LayoutDocument>, String>,
        clock: f64,
    ) -> PutOutcome {
        if self.workspace_id.as_deref() != Some(workspace_id) {
            return PutOutcome::Ignored;
        }
        let Some((in_flight_seq, _)) = self.in_flight_put else {
            return PutOutcome::Ignored;
        };
        if seq != in_flight_seq {
            return PutOutcome::Ignored;
        }
        self.in_flight_put = None;

        match result {
            Ok(Ok(saved)) => {
                if saved.revision >= self.revision {
                    self.revision = saved.revision;
                }
                self.failures = 0;
                self.retried_conflict = false;
                self.in_flight_ops.clear();
                self.in_flight_layout = None;
                if !self.dirty {
                    PutOutcome::Saved(saved.layout)
                } else {
                    let next = if !self.pending_ops.is_empty() {
                        Some(apply_sync_ops(saved.layout, &self.pending_ops))
                    } else {
                        None
                    };
                    PutOutcome::Saved(next)
                }
            }
            Ok(Err(server_doc)) if !self.retried_conflict => {
                // Current web behaviour (since bc9394d1): resave the local layout as-is on the
                // server's newer revision instead of replaying ops onto the server doc.
                self.retried_conflict = true;
                self.revision = self.revision.max(server_doc.revision);
                let rebased = self
                    .in_flight_layout
                    .clone()
                    .unwrap_or_else(|| apply_sync_ops(server_doc.layout, &self.in_flight_ops));
                self.put_seq = self.put_seq.wrapping_add(1);
                self.in_flight_put = Some((self.put_seq, server_doc.revision));
                PutOutcome::RetryConflict {
                    workspace_id: workspace_id.to_owned(),
                    seq: self.put_seq,
                    request: Box::new(PutLayoutRequest {
                        base_revision: server_doc.revision,
                        layout: rebased.clone(),
                    }),
                    rebased,
                }
            }
            Ok(Err(server_doc)) => {
                self.revision = self.revision.max(server_doc.revision);
                self.in_flight_layout = None;
                self.restore_failed_ops();
                self.failures += 1;
                if self.failures <= MAX_FLUSH_RETRIES {
                    let backoff = SYNC_DEBOUNCE_SECS * (1u32 << self.failures) as f64;
                    self.debounce_due = Some(clock + backoff);
                }
                PutOutcome::Failed
            }
            Err(_) => {
                self.in_flight_layout = None;
                self.restore_failed_ops();
                self.failures += 1;
                if self.failures <= MAX_FLUSH_RETRIES {
                    let backoff = SYNC_DEBOUNCE_SECS * (1u32 << self.failures) as f64;
                    self.debounce_due = Some(clock + backoff);
                }
                PutOutcome::Failed
            }
        }
    }

    fn restore_failed_ops(&mut self) {
        let mut combined = std::mem::take(&mut self.in_flight_ops);
        combined.append(&mut self.pending_ops);
        self.pending_ops = combined;
        self.dirty = true;
        self.retried_conflict = false;
    }
}
