//! Real-time WebSocket event multiplexer for `mahcode-server`.
//!
//! [`ws_handler`] upgrades an HTTP connection (mounted at `GET /api/ws`)
//! to a WebSocket and bridges [`AppState`]'s [`EventBus`](mahcode_core::EventBus)
//! to the client: every [`SystemEvent`](mahcode_core::SystemEvent) published
//! on the bus is serialized as JSON and forwarded to connected clients
//! (subject to the client's session filter), while incoming client text
//! frames are deserialized as [`ClientCommand`]s and acted upon
//! (subscribe, ping, cancel, send message).
//!
//! ## Wire protocol
//!
//! Client messages are JSON objects tagged with `"command"`:
//! `{"command":"ping"}`, `{"command":"subscribe","session_id":null}`,
//! `{"command":"cancel","session_id":"..."}`,
//! `{"command":"send_message","session_id":"...","content":"..."}`.
//! Server messages are JSON objects tagged with `"kind"`:
//! `{"kind":"pong"}`, `{"kind":"subscribed","session_id":null}`,
//! `{"kind":"event","type":"thinking_delta",...}`,
//! `{"kind":"error","message":"..."}`.

use axum::extract::ws::{Message, WebSocket};
use axum::{
    extract::{State, WebSocketUpgrade},
    http::{HeaderMap, Uri, header::HOST, header::ORIGIN, uri::Authority},
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use mahcode_core::tool::{PermissionCapability, PermissionDecision};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::AppState;
use crate::permissions::PermissionPrompt;
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent};

// ---------------------------------------------------------------------------
// Wire protocol
// ---------------------------------------------------------------------------

/// Maximum number of sessions a single WebSocket client may watch at once.
pub const WATCH_MAX_SESSIONS: usize = 8;

/// Client-to-server control command, received as a JSON text frame.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum ClientCommand {
    /// Ping the connection; the server replies with [`ServerMessage::Pong`].
    Ping,
    /// Filter subsequent events to `session_id` (`None` = every session).
    Subscribe { session_id: Option<SessionId> },
    /// Replace the socket's watched session set (deduplicated, capped at [`WATCH_MAX_SESSIONS`]).
    Watch { session_ids: Vec<SessionId> },
    /// Request cancellation of the active [`mahcode_agent::CancellationToken`]
    /// for a session.
    Cancel { session_id: SessionId },
    /// Append a user message to a session's transcript.
    ///
    /// When `model` is `Some`, it overrides the configured default model for
    /// this turn (`dispatch_turn`). Missing on the wire defaults to `None`.
    SendMessage {
        session_id: SessionId,
        content: String,
        #[serde(default)]
        message_id: Option<MessageId>,
        #[serde(default)]
        model: Option<String>,
    },
    /// Persist and process several queued messages in one runner turn.
    SendMessages {
        session_id: SessionId,
        batch_id: MessageId,
        messages: Vec<(MessageId, String)>,
        #[serde(default)]
        model: Option<String>,
    },
    /// Persist the user's answer for an outstanding question tool call and
    /// resume that assistant turn.
    AnswerQuestion {
        session_id: SessionId,
        message_id: MessageId,
        call_id: String,
        answer: String,
    },
    /// Resolve a pending filesystem permission prompt.
    AnswerPermission {
        session_id: SessionId,
        request_id: String,
        decision: PermissionDecision,
    },
    /// Deliver a steer to the active runner at its next safe boundary.
    Steer {
        session_id: SessionId,
        steer_id: MessageId,
        content: String,
    },
    /// Take back a message that waits for a compaction to finish.
    RemoveWaiting {
        session_id: SessionId,
        message_id: MessageId,
    },
    /// Interrupt the running work and deliver a steer that is still waiting.
    /// A no-op once the agent has taken it.
    ForceSteer {
        session_id: SessionId,
        steer_id: MessageId,
    },
    /// Synthesize a structured compaction checkpoint for `session_id`,
    /// streaming `ThinkingDelta` and `TokenDelta` chunks to the client while
    /// preserving earlier messages for visual history.
    Compact {
        session_id: SessionId,
        #[serde(default)]
        model: Option<String>,
    },
    /// Enable or disable this session's watchdog opt-in.
    SetWatchdogEnabled {
        session_id: SessionId,
        enabled: bool,
    },
}

/// Server-to-client message, sent as a JSON text frame.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Reply to [`ClientCommand::Ping`].
    Pong,
    /// Confirmation of [`ClientCommand::Subscribe`].
    Subscribed { session_id: Option<SessionId> },
    /// Confirmation of [`ClientCommand::Watch`] with the accepted deduplicated set.
    Watching { session_ids: Vec<SessionId> },
    /// A live [`SystemEvent`] forwarded from the event bus.
    Event(SystemEvent),
    /// An error condition reported back to the client.
    Error { message: String },
    /// The user message has been durably persisted and may be removed from the client outbox.
    MessageAccepted { message_id: MessageId },
    /// All messages in a queued batch have been durably persisted.
    MessagesAccepted { batch_id: MessageId },
    /// The active runner accepted a steer.
    SteerAccepted { steer_id: MessageId },
    /// No active runner remained to accept the steer.
    SteerRejected { steer_id: MessageId, reason: String },
    /// A filesystem tool is waiting for user approval. Arguments are omitted
    /// because write payloads can contain full file contents and secrets.
    PermissionRequested {
        request_id: String,
        session_id: SessionId,
        prompt_session_id: SessionId,
        message_id: MessageId,
        call_id: String,
        tool_name: String,
        canonical_target: std::path::PathBuf,
        suggested_directory: std::path::PathBuf,
        capability: PermissionCapability,
        /// Full description for non-filesystem approvals (automations).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

// ---------------------------------------------------------------------------
// Handler
// ---------------------------------------------------------------------------

/// Largest inbound WebSocket message/frame accepted from a client. Client
/// frames are small JSON commands; the cap bounds memory per connection.
pub(crate) const MAX_WS_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// `GET /api/ws` — upgrade the HTTP connection to a WebSocket and bridge the
/// event bus to the client.
///
/// Every accepted connection runs [`connection_task`]: one logical direction
/// forwards bus events to the socket, the other interprets client frames as
/// commands.
pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    // Echo `mahcode.v1` when requested: browsers that authenticate through a
    // `mahcode.bearer.<token>` subprotocol entry fail the handshake unless one
    // of their requested subprotocols is selected.
    ws.protocols([crate::cors::WS_PROTOCOL])
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection_task(socket, state))
        .into_response()
}

pub(crate) fn origin_matches_request(
    headers: &HeaderMap,
    request_uri: &Uri,
    allow_non_loopback_host: bool,
) -> bool {
    let Some(origin) = headers.get(ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str().map(str::trim) else {
        return false;
    };
    let Ok(origin_uri) = origin.parse::<Uri>() else {
        return false;
    };
    let Some(origin_scheme) = origin_uri.scheme_str() else {
        return false;
    };
    let Some(origin_authority) = origin_uri.authority() else {
        return false;
    };
    if !matches!(origin_scheme, "http" | "https")
        || !matches!(origin_uri.path(), "" | "/")
        || origin_uri.query().is_some()
        || origin_authority.as_str().contains('@')
    {
        return false;
    }
    let Some(request_host) = headers.get(HOST).and_then(|host| host.to_str().ok()) else {
        return false;
    };
    let Ok(request_authority) = request_host.parse::<Authority>() else {
        return false;
    };
    let expected_scheme = request_uri.scheme_str().or(if allow_non_loopback_host {
        None
    } else {
        Some("http")
    });
    if expected_scheme.is_some_and(|scheme| origin_scheme != scheme)
        || !allow_non_loopback_host && !is_loopback_host(request_authority.host())
    {
        return false;
    }
    authorities_match(origin_authority, &request_authority, origin_scheme)
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

fn authorities_match(origin: &Authority, request: &Authority, scheme: &str) -> bool {
    let default_port = if scheme == "https" { 443 } else { 80 };
    origin.host().eq_ignore_ascii_case(request.host())
        && origin.port_u16().unwrap_or(default_port) == request.port_u16().unwrap_or(default_port)
}

/// One live WebSocket connection.
///
/// Multiplexes the event-bus receive stream and the client frame stream with
/// [`tokio::select!`]. Socket writes are funnelled through an unbounded MPSC
/// channel owned by a dedicated writer task, so the sink is never borrowed
/// from both select arms at once.
async fn connection_task(socket: WebSocket, state: AppState) {
    let (mut sink, mut stream) = socket.split();
    let mut bus_rx = state.event_bus.subscribe();
    let mut permission_rx = state.permission_service.subscribe();
    let mut subscribed_sessions: Option<Vec<SessionId>> = None;
    let mut legacy_subscribe = false;
    let mut child_sessions: std::collections::HashSet<SessionId> = std::collections::HashSet::new();

    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

    let writer = tokio::spawn(async move {
        while let Some(payload) = out_rx.recv().await {
            if sink.send(Message::Text(payload.into())).await.is_err() {
                return;
            }
        }
    });

    let run = async {
        loop {
            tokio::select! {
                // Outgoing: event bus -> client socket.
                event = bus_rx.recv() => {
                    match event {
                        Ok(event) => {
                            if let SystemEvent::SubagentSpawned {
                                parent_session_id,
                                child_session_id,
                                ..
                            } = &event
                            {
                                if watched_contains(&subscribed_sessions, *parent_session_id)
                                    || child_sessions.contains(parent_session_id)
                                {
                                    child_sessions.insert(*child_session_id);
                                }
                            }
                            if let SystemEvent::SessionCreated { session_id: created } = &event
                                && let Ok(Some(record)) = state.db.get_session(created)
                                && record.owner_session_id.is_some_and(|o| {
                                    watched_contains(&subscribed_sessions, o)
                                        || child_sessions.contains(&o)
                                })
                            {
                                child_sessions.insert(*created);
                            }
                            let is_global_session_meta = matches!(
                                event,
                                SystemEvent::SessionCreated { .. }
                                    | SystemEvent::SessionRenamed { .. }
                                    | SystemEvent::SessionStatusChanged { .. }
                                    | SystemEvent::SessionReadChanged { .. }
                                    | SystemEvent::SessionMetadataChanged { .. }
                                    | SystemEvent::SessionModelChanged { .. }
                                    | SystemEvent::SessionDeleted { .. }
                                    | SystemEvent::SessionMigrationStarted { .. }
                                    | SystemEvent::SessionMigrationFinished { .. }
                                    | SystemEvent::SessionHandoffStarted { .. }
                                    | SystemEvent::SessionHandoffFinished { .. }
                                    | SystemEvent::SessionCombineUpdated { .. }
                                    | SystemEvent::SessionCombineRemoved { .. }
                                    | SystemEvent::SessionCombineRetry { .. }
                                    | SystemEvent::SessionCombineQueued { .. }
                                    | SystemEvent::WorkspaceCreated { .. }
                                    | SystemEvent::WorkspaceUpdated { .. }
                                    | SystemEvent::WorkspaceDeleted { .. }
                                    | SystemEvent::UiStateChanged { .. }
                                    | SystemEvent::UsageUpdated { .. }
                                    | SystemEvent::WorkspaceLayoutChanged { .. }
                                    | SystemEvent::AutomationUpdated { .. }
                                    | SystemEvent::AutomationRun { .. }
                                    | SystemEvent::ReflectionStarted { .. }
                                    | SystemEvent::ReflectionFinished { .. }
                            );
                            if !is_global_session_meta && subscribed_sessions.is_some() {
                                let ev_sid = event_session_id(&event);
                                let matches_parent = ev_sid
                                    .is_some_and(|sid| watched_contains(&subscribed_sessions, sid));
                                let matches_child =
                                    ev_sid.is_some_and(|sid| child_sessions.contains(&sid));
                                if !matches_parent && !matches_child {
                                    continue;
                                }
                            }
                            let Ok(json) = serde_json::to_string(&ServerMessage::Event(event)) else {
                                warn!("failed to serialize system event for websocket client");
                                continue;
                            };
                            if out_tx.send(json).is_err() {
                                return; // the writer task is gone
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            warn!(skipped, "websocket event-bus receiver lagged behind");
                            if resync_after_lag(&state, &subscribed_sessions, &mut child_sessions, &out_tx)
                                .is_err()
                            {
                                return;
                            }
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
                // Outgoing: permission broker -> subscribed session.
                permission = permission_rx.recv() => {
                    match permission {
                        Ok(prompt) => {
                            let is_subscribed = watched_contains(&subscribed_sessions, prompt.prompt_session_id)
                                || watched_contains(&subscribed_sessions, prompt.session_id);
                            if !is_subscribed {
                                continue;
                            }
                            if !send_permission_prompt(&out_tx, prompt) {
                                return;
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            warn!(skipped, "websocket permission receiver lagged behind");
                            if let Some(ids) = subscribed_sessions.as_deref() {
                                for &session_id in ids {
                                    for prompt in state.permission_service.pending_for_session(session_id) {
                                        if !send_permission_prompt(&out_tx, prompt) {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
                // Incoming: client socket -> control command.
                frame = stream.next() => match frame {
                    Some(Ok(Message::Text(text))) => {
                        if process_command(
                            &text,
                            &state,
                            &mut subscribed_sessions,
                            &mut legacy_subscribe,
                            &mut child_sessions,
                            &out_tx,
                        )
                        .is_err()
                        {
                            return;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => return,
                    Some(Ok(_)) => {} // binary frames, pings, pongs: ignore
                    Some(Err(_)) => return,
                },
            }
        }
    };

    run.await;
    writer.abort();
    let _ = writer.await;
}

/// The session that `event` is about, if any.
pub(crate) fn event_session_id(event: &SystemEvent) -> Option<SessionId> {
    match event {
        SystemEvent::TokenDelta { session_id, .. }
        | SystemEvent::WatchdogStatus { session_id, .. }
        | SystemEvent::ProjectCompactionSettings { session_id, .. }
        | SystemEvent::WatchdogThinkingDelta { session_id, .. }
        | SystemEvent::WatchdogMessage { session_id, .. }
        | SystemEvent::ToolStarted { session_id, .. }
        | SystemEvent::ToolCallPending { session_id, .. }
        | SystemEvent::ToolCompleted { session_id, .. }
        | SystemEvent::ThinkingDelta { session_id, .. }
        | SystemEvent::StepProgress { session_id, .. }
        | SystemEvent::ProviderRetry { session_id, .. }
        | SystemEvent::BotContextUpdateStarted { session_id, .. }
        | SystemEvent::BotContextProgress { session_id, .. }
        | SystemEvent::BotContextUpdateFinished { session_id, .. }
        | SystemEvent::BotContextChanged { session_id, .. }
        | SystemEvent::CompactionStarted { session_id }
        | SystemEvent::CompactionCompleted { session_id, .. }
        | SystemEvent::TurnCompleted { session_id, .. }
        | SystemEvent::QuestionRequested { session_id, .. }
        | SystemEvent::SessionIdle { session_id }
        | SystemEvent::SessionRenamed { session_id, .. }
        | SystemEvent::SessionCreated { session_id }
        | SystemEvent::SessionMetadataChanged { session_id, .. }
        | SystemEvent::SessionModelChanged { session_id, .. }
        | SystemEvent::SessionDeleted { session_id }
        | SystemEvent::SessionStatusChanged { session_id, .. }
        | SystemEvent::SessionReadChanged { session_id, .. }
        | SystemEvent::ProcessStarted { session_id, .. }
        | SystemEvent::ProcessOutput { session_id, .. }
        | SystemEvent::ProcessFinished { session_id, .. }
        | SystemEvent::UserMessageAdded { session_id, .. }
        | SystemEvent::SessionHistoryChanged { session_id }
        | SystemEvent::SessionMigrationStarted { session_id, .. }
        | SystemEvent::SessionMigrationFinished { session_id, .. }
        | SystemEvent::SessionSummaryProgress { session_id, .. }
        | SystemEvent::UtilityRetry { session_id, .. }
        | SystemEvent::UtilityQueued { session_id, .. }
        | SystemEvent::WaitingMessagesChanged { session_id, .. }
        | SystemEvent::SessionHandoffStarted { session_id, .. }
        | SystemEvent::SessionHandoffFinished { session_id, .. } => Some(*session_id),
        SystemEvent::SubagentSpawned {
            parent_session_id, ..
        }
        | SystemEvent::SubagentCompleted {
            parent_session_id, ..
        } => Some(*parent_session_id),
        SystemEvent::ErrorOccurred { session_id, .. } => *session_id,
        SystemEvent::AutomationUpdated { .. }
        | SystemEvent::AutomationRun { .. }
        | SystemEvent::ReflectionStarted { .. }
        | SystemEvent::SessionCombineUpdated { .. }
        | SystemEvent::SessionCombineRemoved { .. }
        | SystemEvent::SessionCombineRetry { .. }
        | SystemEvent::SessionCombineQueued { .. }
        | SystemEvent::WorkspaceCreated { .. }
        | SystemEvent::WorkspaceUpdated { .. }
        | SystemEvent::WorkspaceDeleted { .. }
        | SystemEvent::UiStateChanged { .. }
        | SystemEvent::UsageUpdated { .. }
        | SystemEvent::WorkspaceLayoutChanged { .. }
        | SystemEvent::ReflectionFinished { .. } => None,
    }
}

/// Interpret one client text frame as a [`ClientCommand`] and act on it.
///
/// Returns `Err(())` only when the reply channel is closed, which means the
/// connection should be torn down. Invalid JSON is answered with
/// [`ServerMessage::Error`] without closing the connection.
pub(crate) fn watched_contains(
    watched: &Option<Vec<SessionId>>,
    session_id: SessionId,
) -> bool {
    watched
        .as_deref()
        .is_some_and(|ids| ids.contains(&session_id))
}

/// Deduplicate `session_ids` preserving order and cap at [`WATCH_MAX_SESSIONS`].
pub(crate) fn normalize_watch_ids(session_ids: Vec<SessionId>) -> Vec<SessionId> {
    let mut out = Vec::with_capacity(session_ids.len().min(WATCH_MAX_SESSIONS));
    for id in session_ids {
        if !out.contains(&id) {
            out.push(id);
            if out.len() >= WATCH_MAX_SESSIONS {
                break;
            }
        }
    }
    out
}

fn prepare_watched_session(
    state: &AppState,
    session_id: SessionId,
    child_sessions: &mut std::collections::HashSet<SessionId>,
    out_tx: &mpsc::UnboundedSender<String>,
) -> Result<(), ()> {
    let routed = state
        .db
        .list_descendant_session_ids(&session_id)
        .and_then(|mut ids| {
            ids.extend(state.db.list_attached_session_ids(&session_id)?);
            Ok(ids)
        });
    match routed {
        Ok(descendants) => child_sessions.extend(descendants),
        Err(error) => {
            send_json(
                out_tx,
                ServerMessage::Error {
                    message: format!("failed to restore child session routing: {error}"),
                },
            );
        }
    }
    if let Err(error) = state.db.deliver_pending_subagent_results(&session_id) {
        send_json(
            out_tx,
            ServerMessage::Error {
                message: format!("failed to load completed subagent reports: {error}"),
            },
        );
    }
    if let Ok(Some(record)) = state.db.pending_question_call(&session_id)
        && let Ok(event) = crate::dispatch::event_from_pending_question(session_id, record)
    {
        send_json(out_tx, ServerMessage::Event(event));
    }
    for prompt in state.permission_service.pending_for_session(session_id) {
        if !send_permission_prompt(out_tx, prompt) {
            return Err(());
        }
    }
    let waiting = crate::held_messages::waiting_list(state, session_id);
    if !waiting.is_empty() {
        let event = SystemEvent::WaitingMessagesChanged { session_id, messages: waiting, taken: Vec::new() };
        send_json(out_tx, ServerMessage::Event(event));
    }
    Ok(())
}

/// Events were dropped for this client: re-send pending prompts and tell it to
/// re-read each watched session. Both are messages every client already handles.
fn resync_after_lag(
    state: &AppState,
    watched: &Option<Vec<SessionId>>,
    child_sessions: &mut std::collections::HashSet<SessionId>,
    out_tx: &mpsc::UnboundedSender<String>,
) -> Result<(), ()> {
    for &session_id in watched.as_deref().unwrap_or_default() {
        prepare_watched_session(state, session_id, child_sessions, out_tx)?;
        send_json(
            out_tx,
            ServerMessage::Event(SystemEvent::SessionHistoryChanged { session_id }),
        );
        emit_session_status_snapshot(state, session_id, out_tx);
    }
    emit_running_children(state, child_sessions, out_tx);
    Ok(())
}

fn emit_session_status_snapshot(
    state: &AppState,
    session_id: SessionId,
    out_tx: &mpsc::UnboundedSender<String>,
) {
    send_json(
        out_tx,
        ServerMessage::Event(crate::watchdog_runtime::watchdog_status_event(
            state,
            session_id,
        )),
    );
    send_json(
        out_tx,
        ServerMessage::Event(crate::watchdog_runtime::compaction_settings_event(
            state,
            session_id,
        )),
    );
}

fn emit_running_children(
    state: &AppState,
    child_sessions: &std::collections::HashSet<SessionId>,
    out_tx: &mpsc::UnboundedSender<String>,
) {
    for child_id in child_sessions.iter() {
        if let Ok(Some(child)) = state.db.get_session(child_id)
            && child.status == SessionStatus::Running
        {
            send_json(
                out_tx,
                ServerMessage::Event(SystemEvent::SessionStatusChanged {
                    session_id: *child_id,
                    status: SessionStatus::Running,
                }),
            );
        }
    }
}

/// Retarget a single-session set only for legacy `Subscribe` clients; a
/// `Watch` set is explicit and must never be rewritten implicitly.
pub(crate) fn maybe_retarget_single_subscription(
    subscribed_sessions: &mut Option<Vec<SessionId>>,
    legacy_subscribe: bool,
    session_id: SessionId,
) {
    if legacy_subscribe
        && let Some(ids) = subscribed_sessions.as_mut()
        && ids.len() == 1
    {
        ids[0] = session_id;
    }
}

fn process_command(
    text: &str,
    state: &AppState,
    subscribed_sessions: &mut Option<Vec<SessionId>>,
    legacy_subscribe: &mut bool,
    child_sessions: &mut std::collections::HashSet<SessionId>,
    out_tx: &mpsc::UnboundedSender<String>,
) -> Result<(), ()> {
    let command: ClientCommand = match serde_json::from_str(text) {
        Ok(command) => command,
        Err(error) => {
            send_json(
                out_tx,
                ServerMessage::Error {
                    message: format!("invalid command: {error}"),
                },
            );
            return Ok(());
        }
    };

    match command {
        ClientCommand::Ping => {
            send_json(out_tx, ServerMessage::Pong);
        }
        ClientCommand::Subscribe { session_id } => {
            *subscribed_sessions = session_id.map(|id| vec![id]);
            *legacy_subscribe = true;
            child_sessions.clear();
            if let Some(session_id) = session_id {
                prepare_watched_session(state, session_id, child_sessions, out_tx)?;
            }
            // The acknowledgement is the synchronization point for clients
            // that fetch history immediately after subscribing. Deliver
            // completion reports first so that fetch cannot miss them.
            send_json(out_tx, ServerMessage::Subscribed { session_id });
            if let Some(session_id) = session_id {
                emit_session_status_snapshot(state, session_id, out_tx);
                emit_running_children(state, child_sessions, out_tx);
            }
        }
        ClientCommand::Watch { session_ids } => {
            let ids = normalize_watch_ids(session_ids);
            // Newly opened chats: whoever opened one waits for its compaction.
            for id in &ids {
                if !watched_contains(subscribed_sessions, *id) {
                    crate::bot_compactor::hurry(id);
                }
            }
            *subscribed_sessions = Some(ids.clone());
            *legacy_subscribe = false;
            child_sessions.clear();
            for &session_id in &ids {
                prepare_watched_session(state, session_id, child_sessions, out_tx)?;
            }
            send_json(
                out_tx,
                ServerMessage::Watching {
                    session_ids: ids.clone(),
                },
            );
            for session_id in ids {
                emit_session_status_snapshot(state, session_id, out_tx);
            }
            emit_running_children(state, child_sessions, out_tx);
        }
        ClientCommand::Cancel { session_id } => {
            if state.db.get_session(&session_id).ok().flatten().is_none() {
                debug!(%session_id, "ignored cancellation for unknown session");
                return Ok(());
            }
            // Latch and epoch bump run inline so a SendMessage that follows
            // this Cancel on the same socket is not discarded by it.
            match crate::session_stop::begin_user_stop(state, session_id) {
                Ok(pending) => {
                    let state = state.clone();
                    tokio::spawn(async move {
                        let outcome = crate::session_stop::finish_stop(&state, pending).await;
                        debug!(
                            %session_id,
                            cancelled = outcome.cancelled(),
                            "session stopped via websocket"
                        );
                    });
                }
                Err(error) => debug!(%session_id, %error, "failed to stop session"),
            }
        }
        ClientCommand::SendMessage {
            session_id,
            content,
            model,
            message_id,
        } => {
            maybe_retarget_single_subscription(subscribed_sessions, *legacy_subscribe, session_id);
            if let Some(lock) = crate::combine_state::active_combine(&session_id) {
                let _ = out_tx.send(
                    serde_json::to_string(&ServerMessage::Error {
                        message: format!(
                            "Session is locked by combine job {} ({}). Cancel or finish the combine before sending messages.",
                            lock.job_id, lock.status
                        ),
                    })
                    .unwrap_or_default(),
                );
                return Ok(());
            }
            // The agent turn runs in the background so the command round trip
            // stays fast; progress and results stream back through the event
            // bus as [`SystemEvent`]s.
            let state = state.clone();
            let ack_tx = out_tx.clone();
            let mut ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
            let messages = vec![(content, message_id)];
            ticket.hold(&state, &messages, model.as_deref(), Some(&ack_tx), None);
            tokio::spawn(async move {
                crate::turn_queue::dispatch_turn_queued(
                    state,
                    session_id,
                    messages,
                    model,
                    Some(ack_tx),
                    None,
                    ticket,
                )
                .await;
            });
        }
        ClientCommand::SendMessages {
            session_id,
            batch_id,
            messages,
            model,
        } => {
            maybe_retarget_single_subscription(subscribed_sessions, *legacy_subscribe, session_id);
            if let Some(lock) = crate::combine_state::active_combine(&session_id) {
                let _ = out_tx.send(
                    serde_json::to_string(&ServerMessage::Error {
                        message: format!(
                            "Session is locked by combine job {} ({}). Cancel or finish the combine before sending messages.",
                            lock.job_id, lock.status
                        ),
                    })
                    .unwrap_or_default(),
                );
                return Ok(());
            }
            let state = state.clone();
            let ack_tx = out_tx.clone();
            let mut ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
            let messages: Vec<_> = messages.into_iter().map(|(id, content)| (content, Some(id))).collect();
            ticket.hold(&state, &messages, model.as_deref(), Some(&ack_tx), Some(batch_id));
            tokio::spawn(async move {
                crate::turn_queue::dispatch_turn_queued(
                    state,
                    session_id,
                    messages,
                    model,
                    Some(ack_tx),
                    Some(batch_id),
                    ticket,
                )
                .await;
            });
        }
        ClientCommand::AnswerQuestion {
            session_id,
            message_id,
            call_id,
            answer,
        } => {
            maybe_retarget_single_subscription(subscribed_sessions, *legacy_subscribe, session_id);
            let state = state.clone();
            tokio::spawn(async move {
                crate::dispatch::dispatch_answer_question(
                    state, session_id, message_id, call_id, answer,
                )
                .await;
            });
        }
        ClientCommand::AnswerPermission {
            session_id,
            request_id,
            decision,
        } => {
            let is_authorized = subscribed_sessions.as_deref().is_some_and(|ids| {
                ids.iter().any(|&sub_id| {
                    sub_id == session_id
                        || state
                            .permission_service
                            .is_session_authorized(sub_id, &request_id)
                })
            });
            if !is_authorized {
                send_json(
                    out_tx,
                    ServerMessage::Error {
                        message: "subscribe to the permission request's session before answering"
                            .into(),
                    },
                );
            } else if let Err(message) =
                state
                    .permission_service
                    .resolve(session_id, &request_id, decision)
            {
                send_json(out_tx, ServerMessage::Error { message });
            }
        }
        ClientCommand::Steer {
            session_id,
            steer_id,
            content,
        } => {
            use crate::session_steer::{SteerStart, begin_steer};
            if crate::held_messages::hold_steer(state, session_id, steer_id, &content) {
                send_steer_outcome(out_tx, steer_id, crate::session_steer::SteerOutcome::Accepted);
                return Ok(());
            }
            match begin_steer(state, session_id, steer_id, content, true) {
                SteerStart::Pending(pending) => {
                    let out_tx = out_tx.clone();
                    tokio::spawn(async move {
                        let outcome = pending.finish().await;
                        send_steer_outcome(&out_tx, steer_id, outcome);
                    });
                }
                SteerStart::Done(outcome) => send_steer_outcome(out_tx, steer_id, outcome),
            }
        }
        ClientCommand::ForceSteer { session_id, steer_id } => {
            crate::session_steer::force_steer(state, session_id, steer_id);
        }
        ClientCommand::RemoveWaiting { session_id, message_id } => {
            crate::held_messages::remove(state, session_id, message_id);
        }
        ClientCommand::Compact { session_id, model } => {
            maybe_retarget_single_subscription(subscribed_sessions, *legacy_subscribe, session_id);
            let _ = state.event_bus.publish(
                crate::watchdog_runtime::compaction_settings_event(state, session_id),
            );
            let state = state.clone();
            tokio::spawn(async move {
                crate::dispatch_compact::dispatch_compact(state, session_id, model).await;
            });
        }
        ClientCommand::SetWatchdogEnabled {
            session_id,
            enabled,
        } => {
            // The opt-in is per session; `.mc/watchdog.md` is never rewritten.
            let previous = state.db.session_watchdog_enabled(&session_id).ok();
            let apply = || -> Result<std::path::PathBuf, String> {
                let session = state
                    .db
                    .get_session(&session_id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "unknown session".to_string())?;
                let project = state
                    .db
                    .get_project_by_id(&session.project_id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "session project was not found".to_string())?;
                // Wake watchdog loops watching the same workspace, which can
                // differ from the project root.
                let workspace_root =
                    crate::routes_git::resolve_session_workspace(&project, &session);
                state
                    .db
                    .set_session_watchdog_enabled(&session_id, enabled)
                    .map_err(|error| error.to_string())?;
                Ok(workspace_root)
            };
            match apply() {
                Ok(workspace_root) => {
                    // Only a real change invalidates queued work; re-issuing the
                    // same state must not cancel an in-flight evaluation.
                    if previous != Some(enabled) {
                        crate::watchdog_runtime::notify_config_changed(&workspace_root);
                    }
                    maybe_retarget_single_subscription(subscribed_sessions, *legacy_subscribe, session_id);
                    let _ =
                        state
                            .event_bus
                            .publish(crate::watchdog_runtime::watchdog_status_event(
                                state, session_id,
                            ));
                }
                Err(message) => {
                    send_json(out_tx, ServerMessage::Error { message });
                }
            }
        }
    }

    Ok(())
}

fn send_permission_prompt(
    out_tx: &mpsc::UnboundedSender<String>,
    prompt: PermissionPrompt,
) -> bool {
    send_json(
        out_tx,
        ServerMessage::PermissionRequested {
            request_id: prompt.request_id,
            session_id: prompt.session_id,
            prompt_session_id: prompt.prompt_session_id,
            message_id: prompt.message_id,
            call_id: prompt.call_id,
            tool_name: prompt.tool_name,
            canonical_target: prompt.canonical_target,
            suggested_directory: prompt.suggested_directory,
            capability: prompt.capability,
            detail: prompt.detail,
        },
    )
}

/// Serialize `message` to JSON and hand it to the writer channel.
///
/// Returns `false` when the channel is closed (the socket writer is gone).
fn send_json(out_tx: &mpsc::UnboundedSender<String>, message: ServerMessage) -> bool {
    serde_json::to_string(&message)
        .ok()
        .and_then(|payload| out_tx.send(payload).ok())
        .is_some()
}

pub(super) fn send_message_accepted(out_tx: &mpsc::UnboundedSender<String>, message_id: MessageId) {
    send_json(out_tx, ServerMessage::MessageAccepted { message_id });
}

pub(super) fn send_messages_accepted(out_tx: &mpsc::UnboundedSender<String>, batch_id: MessageId) {
    send_json(out_tx, ServerMessage::MessagesAccepted { batch_id });
}

/// Report a settled steer to the client that sent it.
fn send_steer_outcome(
    out_tx: &mpsc::UnboundedSender<String>,
    steer_id: MessageId,
    outcome: crate::session_steer::SteerOutcome,
) {
    use crate::session_steer::{NO_ACTIVE_TURN, SteerOutcome};
    let message = match outcome {
        SteerOutcome::Accepted => ServerMessage::SteerAccepted { steer_id },
        SteerOutcome::NoActiveTurn => ServerMessage::SteerRejected {
            steer_id,
            reason: NO_ACTIVE_TURN.to_string(),
        },
        SteerOutcome::Rejected(reason) => ServerMessage::SteerRejected { steer_id, reason },
    };
    send_json(out_tx, message);
}

#[cfg(test)]
#[path = "ws_watch_tests.rs"]
mod ws_watch_tests;
