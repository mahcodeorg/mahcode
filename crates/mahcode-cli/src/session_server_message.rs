//! Inbound server WebSocket message processing for the TUI event loop.

use std::collections::HashMap;

use mahcode_core::{SessionId, SystemEvent};
use mahcode_tui::{App, McpStatusRow, TuiWsSender, WsServerMessage};
use tokio::sync::mpsc::UnboundedSender;

use super::quota::QuotaPoller;
use super::session_catalog::{self, RefreshResult};
use super::session_switch::{self, HistoryLoadKind, HistoryLoadResult};
use super::skill_refresh::SkillRefreshWorker;
use super::subagent_history::{self, ChildHistoryWorker};

pub(crate) struct ServerMessageContext<'a> {
    pub(crate) app: &'a mut App,
    pub(crate) sender: &'a TuiWsSender,
    pub(crate) switch_tx: &'a UnboundedSender<HistoryLoadResult>,
    pub(crate) http_client: &'a reqwest::Client,
    pub(crate) base_url: &'a str,
    pub(crate) catalog_tx: &'a UnboundedSender<RefreshResult>,
    pub(crate) status_event_revision: &'a mut u64,
    pub(crate) skill_refresh: &'a mut SkillRefreshWorker,
    pub(crate) mcp_tx: &'a UnboundedSender<(SessionId, Vec<McpStatusRow>)>,
    pub(crate) child_history: &'a mut ChildHistoryWorker,
    pub(crate) pending_model_selections: &'a mut HashMap<SessionId, String>,
    pub(crate) quota_poller: &'a mut QuotaPoller,
    pub(crate) active_session_saved_model: &'a mut Option<String>,
    pub(crate) active_session_model_overridden: &'a mut bool,
}

pub(crate) fn process_server_message(ctx: &mut ServerMessageContext<'_>, msg: WsServerMessage) {
    let completed_child = match &msg {
        WsServerMessage::Event(SystemEvent::SubagentCompleted {
            parent_session_id,
            child_session_id,
            ..
        }) => Some((*parent_session_id, *child_session_id)),
        _ => None,
    };
    let model_changed = match &msg {
        WsServerMessage::Event(SystemEvent::SessionModelChanged {
            session_id,
            selected_model,
        }) => Some((*session_id, selected_model.clone())),
        _ => None,
    };
    // Subscribe is the server's completion-report delivery
    // barrier. Refresh history after its acknowledgement so
    // reports committed between the first GET and subscribe
    // are reconciled into the transcript and drawer.
    if let Some(session_id) =
        session_switch::history_refresh_after_subscribe(&msg, ctx.app.active_session_id)
    {
        let revision = ctx.app.session_view_revision();
        session_switch::schedule_history_load(
            ctx.app,
            ctx.switch_tx,
            ctx.http_client,
            ctx.base_url,
            session_id,
            revision,
            HistoryLoadKind::PostSubscribeReconciliation,
        );
    }
    if session_catalog::observe_message(ctx.status_event_revision, &msg) {
        session_catalog::request_refresh(
            ctx.catalog_tx,
            ctx.http_client.clone(),
            ctx.base_url.to_string(),
            ctx.app,
            *ctx.status_event_revision,
        );
    }
    if let Some(session_id) =
        super::skill_refresh::completed_active_session(&msg, ctx.app.active_session_id)
    {
        ctx.skill_refresh.request(session_id);
        session_switch::refresh_mcp(
            session_id,
            ctx.http_client.clone(),
            ctx.base_url.to_string(),
            ctx.mcp_tx.clone(),
        );
    }
    ctx.app.handle_server_message(msg, ctx.sender);
    if let Some((session_id, selected_model)) = model_changed {
        ctx.pending_model_selections.remove(&session_id);
        if ctx.app.active_session_id == Some(session_id) {
            *ctx.active_session_saved_model = selected_model;
            *ctx.active_session_model_overridden = true;
            ctx.quota_poller.sync(ctx.app, true);
        }
    }
    if let Some((parent_id, child_id)) = completed_child
        && ctx.app.active_session_id == Some(parent_id)
        && subagent_history::selected_child(ctx.app) == Some(child_id)
    {
        ctx.child_history.request_visible(ctx.app, true);
    }
}
