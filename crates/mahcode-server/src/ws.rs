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
use mahcode_core::{MessageId, SessionId, SystemEvent};

// ---------------------------------------------------------------------------
// Wire protocol
// ---------------------------------------------------------------------------

/// Client-to-server control command, received as a JSON text frame.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum ClientCommand {
    /// Ping the connection; the server replies with [`ServerMessage::Pong`].
    Ping,
    /// Filter subsequent events to `session_id` (`None` = every session).
    Subscribe { session_id: Option<SessionId> },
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
    /// Synthesize a structured compaction checkpoint for `session_id`,
    /// streaming `ThinkingDelta` and `TokenDelta` chunks to the client while
    /// preserving earlier messages for visual history.
    Compact {
        session_id: SessionId,
        #[serde(default)]
        model: Option<String>,
    },
    /// Enable or disable the project watchdog configuration for a session.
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
    let mut subscribed_session: Option<SessionId> = None;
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
                                if subscribed_session == Some(*parent_session_id)
                                    || child_sessions.contains(parent_session_id)
                                {
                                    child_sessions.insert(*child_session_id);
                                }
                            }
                            let is_global_session_meta = matches!(
                                event,
                                SystemEvent::SessionCreated { .. }
                                    | SystemEvent::SessionRenamed { .. }
                                    | SystemEvent::SessionStatusChanged { .. }
                                    | SystemEvent::SessionMetadataChanged { .. }
                                    | SystemEvent::SessionDeleted { .. }
                                    | SystemEvent::AutomationUpdated { .. }
                                    | SystemEvent::AutomationRun { .. }
                            );
                            if !is_global_session_meta {
                                if let Some(session_id) = subscribed_session.as_ref() {
                                    let ev_sid = event_session_id(&event);
                                    let matches_parent = ev_sid == Some(*session_id);
                                    let matches_child =
                                        ev_sid.is_some_and(|sid| child_sessions.contains(&sid));
                                    if !matches_parent && !matches_child {
                                        continue;
                                    }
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
                            continue;
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
                // Outgoing: permission broker -> subscribed session.
                permission = permission_rx.recv() => {
                    match permission {
                        Ok(prompt) => {
                            let is_subscribed = subscribed_session == Some(prompt.prompt_session_id)
                                || subscribed_session == Some(prompt.session_id);
                            if !is_subscribed {
                                continue;
                            }
                            if !send_permission_prompt(&out_tx, prompt) {
                                return;
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            warn!(skipped, "websocket permission receiver lagged behind");
                            if let Some(session_id) = subscribed_session {
                                for prompt in state.permission_service.pending_for_session(session_id) {
                                    if !send_permission_prompt(&out_tx, prompt) {
                                        return;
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
                            &mut subscribed_session,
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
fn event_session_id(event: &SystemEvent) -> Option<SessionId> {
    match event {
        SystemEvent::TokenDelta { session_id, .. }
        | SystemEvent::WatchdogStatus { session_id, .. }
        | SystemEvent::ProjectCompactionSettings { session_id, .. }
        | SystemEvent::WatchdogThinkingDelta { session_id, .. }
        | SystemEvent::WatchdogMessage { session_id, .. }
        | SystemEvent::ToolStarted { session_id, .. }
        | SystemEvent::ToolCompleted { session_id, .. }
        | SystemEvent::ThinkingDelta { session_id, .. }
        | SystemEvent::StepProgress { session_id, .. }
        | SystemEvent::ProviderRetry { session_id, .. }
        | SystemEvent::CompactionStarted { session_id }
        | SystemEvent::CompactionCompleted { session_id, .. }
        | SystemEvent::TurnCompleted { session_id, .. }
        | SystemEvent::QuestionRequested { session_id, .. }
        | SystemEvent::SessionIdle { session_id }
        | SystemEvent::SessionRenamed { session_id, .. }
        | SystemEvent::SessionCreated { session_id }
        | SystemEvent::SessionMetadataChanged { session_id, .. }
        | SystemEvent::SessionDeleted { session_id }
        | SystemEvent::SessionStatusChanged { session_id, .. } => Some(*session_id),
        SystemEvent::SubagentSpawned {
            parent_session_id, ..
        }
        | SystemEvent::SubagentCompleted {
            parent_session_id, ..
        } => Some(*parent_session_id),
        SystemEvent::ErrorOccurred { session_id, .. } => *session_id,
        SystemEvent::AutomationUpdated { .. } | SystemEvent::AutomationRun { .. } => None,
    }
}

/// Interpret one client text frame as a [`ClientCommand`] and act on it.
///
/// Returns `Err(())` only when the reply channel is closed, which means the
/// connection should be torn down. Invalid JSON is answered with
/// [`ServerMessage::Error`] without closing the connection.
fn process_command(
    text: &str,
    state: &AppState,
    subscribed_session: &mut Option<SessionId>,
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
            *subscribed_session = session_id;
            child_sessions.clear();
            if let Some(session_id) = session_id {
                match state.db.list_descendant_session_ids(&session_id) {
                    Ok(descendants) => child_sessions.extend(descendants),
                    Err(error) => {
                        send_json(
                            out_tx,
                            ServerMessage::Error {
                                message: format!(
                                    "failed to restore child session routing: {error}"
                                ),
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
                    && let Ok(event) =
                        crate::dispatch::event_from_pending_question(session_id, record)
                {
                    send_json(out_tx, ServerMessage::Event(event));
                }
                for prompt in state.permission_service.pending_for_session(session_id) {
                    if !send_permission_prompt(out_tx, prompt) {
                        return Err(());
                    }
                }
            }
            // The acknowledgement is the synchronization point for clients
            // that fetch history immediately after subscribing. Deliver
            // completion reports first so that fetch cannot miss them.
            send_json(
                out_tx,
                ServerMessage::Subscribed {
                    session_id: *subscribed_session,
                },
            );
            if let Some(session_id) = subscribed_session {
                send_json(
                    out_tx,
                    ServerMessage::Event(crate::watchdog_runtime::watchdog_status_event(
                        state,
                        *session_id,
                    )),
                );
                send_json(
                    out_tx,
                    ServerMessage::Event(crate::watchdog_runtime::compaction_settings_event(
                        state,
                        *session_id,
                    )),
                );
            }
        }
        ClientCommand::Cancel { session_id } => {
            if state.db.get_session(&session_id).ok().flatten().is_none() {
                debug!(%session_id, "ignored cancellation for unknown session");
                return Ok(());
            }
            // Latch and epoch bump run inline so a SendMessage that follows
            // this Cancel on the same socket is not discarded by it.
            match crate::session_stop::begin_stop(state, session_id) {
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
            if subscribed_session.is_some() {
                *subscribed_session = Some(session_id);
            }
            // The agent turn runs in the background so the command round trip
            // stays fast; progress and results stream back through the event
            // bus as [`SystemEvent`]s.
            let state = state.clone();
            let ack_tx = out_tx.clone();
            let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
            tokio::spawn(async move {
                crate::turn_queue::dispatch_turn_queued(
                    state,
                    session_id,
                    vec![(content, message_id)],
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
            if subscribed_session.is_some() {
                *subscribed_session = Some(session_id);
            }
            let state = state.clone();
            let ack_tx = out_tx.clone();
            let ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
            tokio::spawn(async move {
                crate::turn_queue::dispatch_turn_queued(
                    state,
                    session_id,
                    messages
                        .into_iter()
                        .map(|(id, content)| (content, Some(id)))
                        .collect(),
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
            if subscribed_session.is_some() {
                *subscribed_session = Some(session_id);
            }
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
            let is_authorized = match *subscribed_session {
                Some(sub_id) => {
                    sub_id == session_id
                        || state
                            .permission_service
                            .is_session_authorized(sub_id, &request_id)
                }
                None => false,
            };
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
            let content_for_persistence = content.clone();
            let active = state
                .active_steers
                .read()
                .expect("steer map lock poisoned")
                .get(&session_id)
                .map(|active| {
                    (
                        active.sender.clone(),
                        active.skills.selected_context(&content),
                    )
                });
            let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
            let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
            let result = active.map(|(sender, skill_context)| {
                sender.send(mahcode_agent::SteerInput {
                    id: steer_id,
                    content: content.clone(),
                    skill_context,
                    persistence_request: persistence_tx,
                    acknowledgment: ack_tx,
                })
            });
            match result {
                Some(Ok(())) => {
                    let out_tx = out_tx.clone();
                    let state = state.clone();
                    tokio::spawn(async move {
                        let persisted = match persistence_rx.await {
                            Ok(persisted_tx) => {
                                let mut message = mahcode_core::Message::user(
                                    session_id,
                                    content_for_persistence,
                                );
                                message.id = steer_id;
                                let persisted = matches!(
                                    state.db.insert_message_once(&message),
                                    Ok(crate::db::MessageInsertResult::Inserted
                                        | crate::db::MessageInsertResult::AlreadyPresent)
                                );
                                let _ = persisted_tx.send(persisted);
                                persisted
                            }
                            Err(_) => false,
                        };
                        if persisted {
                            let _ = state.db.clear_stop_latch(&session_id);
                            // Persistence happened before runner consumption.
                            // Await its post-record acknowledgement before
                            // releasing the client outbox; never reject a
                            // durable steer that may already be in history.
                            let _ = ack_rx.await;
                            send_json(&out_tx, ServerMessage::SteerAccepted { steer_id });
                        } else {
                            let _ = ack_rx.await;
                            send_json(
                                &out_tx,
                                ServerMessage::SteerRejected {
                                    steer_id,
                                    reason: "the active turn has finished accepting input or persistence failed".to_string(),
                                },
                            );
                        }
                    });
                }
                _ => {
                    let already_persisted =
                        state.db.list_messages(&session_id).is_ok_and(|messages| {
                            messages.iter().any(|message| message.id == steer_id)
                        });
                    if already_persisted {
                        send_json(out_tx, ServerMessage::SteerAccepted { steer_id });
                    } else {
                        send_json(
                            out_tx,
                            ServerMessage::SteerRejected {
                                steer_id,
                                reason: "the active turn has finished accepting input".to_string(),
                            },
                        );
                    }
                }
            };
        }
        ClientCommand::Compact { session_id, model } => {
            if subscribed_session.is_some() {
                *subscribed_session = Some(session_id);
            }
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
            let result = state
                .db
                .get_session(&session_id)
                .map_err(|error| error.to_string())
                .and_then(|session| session.ok_or_else(|| "unknown session".to_string()))
                .and_then(|session| {
                    state
                        .db
                        .get_project_by_id(&session.project_id)
                        .map_err(|error| error.to_string())?
                        .ok_or_else(|| "session project was not found".to_string())
                })
                .and_then(|project| {
                    mahcode_agent::WatchdogSettings::set_enabled(
                        std::path::Path::new(&project.path),
                        enabled,
                    )
                    .map_err(|error| error.to_string())?;
                    Ok(project.path)
                });
            match result {
                Ok(project_path) => {
                    crate::watchdog_runtime::notify_config_changed(std::path::Path::new(
                        &project_path,
                    ));
                    if subscribed_session.is_some() {
                        *subscribed_session = Some(session_id);
                    }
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
