//! WebSocket client for streaming daemon events into the TUI.
//!
//! [`TuiWsClient`] dials `mahcode-server`'s WebSocket endpoint
//! (`ws://127.0.0.1:4040/api/ws`), multiplexes incoming frames
//! ([`SystemEvent`], [`Pong`], [`Subscribed`], [`Error`]) onto an internal
//! channel, and accepts outbound control commands ([`WsCommand`]) through
//! [`TuiWsSender`]. The wire protocol mirrors [`mahcode-server::ws`]: client
//! commands are JSON objects tagged with `"command"`, server messages are
//! tagged with `"kind"`.
//!
//! The connection is re-established automatically with a configurable
//! backoff whenever it drops, so the TUI can treat the stream as resilient
//! to daemon restarts.

use std::pin::Pin;
use std::task::{Context, Poll};
use std::{collections::VecDeque, time::Duration};

use futures_util::{SinkExt, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::Message as TungsteniteMessage;

use mahcode_core::{PermissionDecision, SessionId, SystemEvent};

// ---------------------------------------------------------------------------
// Wire protocol
// ---------------------------------------------------------------------------

/// Client-to-server control command, sent as a JSON text frame tagged with
/// `"command"`. Mirrors [`mahcode_server::ws::ClientCommand`].
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum WsCommand {
    /// Ping the connection; the server replies with [`WsServerMessage::Pong`].
    Ping,
    /// Filter subsequent events to `session_id` (`None` = every session).
    Subscribe { session_id: Option<SessionId> },
    /// Request cancellation of the active cancellation token for a session.
    Cancel { session_id: SessionId },
    /// Append a user message to a session's transcript.
    ///
    /// When `model` is `Some`, it overrides the environment-derived default
    /// model for this turn on the server (`dispatch_turn`).
    SendMessage {
        session_id: SessionId,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<mahcode_core::MessageId>,
        #[serde(default)]
        model: Option<String>,
    },
    /// Send several queued messages as separate user entries in one runner turn.
    SendMessages {
        session_id: SessionId,
        batch_id: mahcode_core::MessageId,
        messages: Vec<(mahcode_core::MessageId, String)>,
        #[serde(default)]
        model: Option<String>,
    },
    /// Answer a pending question tool call and resume its assistant turn.
    AnswerQuestion {
        session_id: SessionId,
        message_id: mahcode_core::MessageId,
        call_id: String,
        answer: String,
    },
    /// Resolve an out-of-workspace filesystem permission request.
    AnswerPermission {
        session_id: SessionId,
        request_id: String,
        decision: PermissionDecision,
    },
    /// Add an instruction to a running turn at the next safe step boundary.
    Steer {
        session_id: SessionId,
        steer_id: mahcode_core::MessageId,
        content: String,
    },
    /// Compact the session's conversation context into a structured checkpoint,
    /// streaming thinking and summary deltas back to the client while keeping
    /// the visual transcript history intact.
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

/// Server-to-client message, received as a JSON text frame tagged with
/// `"kind"`. Mirrors [`mahcode_server::ws::ServerMessage`].
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WsServerMessage {
    /// Reply to [`WsCommand::Ping`].
    Pong,
    /// Confirmation of [`WsCommand::Subscribe`].
    Subscribed { session_id: Option<SessionId> },
    /// A live [`SystemEvent`] forwarded from the server's event bus.
    Event(SystemEvent),
    /// An error condition reported back to the client.
    Error { message: String },
    /// Confirmation that a user message was durably persisted.
    MessageAccepted { message_id: mahcode_core::MessageId },
    /// Confirmation that every message in a queued batch was persisted.
    MessagesAccepted { batch_id: mahcode_core::MessageId },
    /// Confirmation that a steer was accepted by a live runner.
    SteerAccepted { steer_id: mahcode_core::MessageId },
    /// A steer arrived after the active runner stopped accepting input.
    SteerRejected {
        steer_id: mahcode_core::MessageId,
        reason: String,
    },
    /// A tool is paused awaiting an explicit filesystem permission decision.
    PermissionRequested {
        request_id: String,
        session_id: SessionId,
        prompt_session_id: SessionId,
        message_id: mahcode_core::MessageId,
        call_id: String,
        tool_name: String,
        canonical_target: std::path::PathBuf,
        suggested_directory: std::path::PathBuf,
        capability: mahcode_core::PermissionCapability,
        /// Full description for non-filesystem approvals (automations).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

/// Configuration for [`TuiWsClient`].
#[derive(Clone, Debug)]
pub struct WsClientConfig {
    /// WebSocket URL of the daemon, e.g. `ws://127.0.0.1:4040/api/ws`.
    pub url: String,
    /// Session to subscribe to automatically once connected (`None` = no
    /// filter: every session's events are streamed).
    pub session_id: Option<SessionId>,
    /// Delay between reconnect attempts after a disconnect.
    pub reconnect_interval: Duration,
    /// Bearer authentication token for remote daemons.
    pub auth_token: Option<String>,
}

impl Default for WsClientConfig {
    fn default() -> Self {
        Self {
            url: "ws://127.0.0.1:4040/api/ws".to_string(),
            session_id: None,
            reconnect_interval: Duration::from_secs(2),
            auth_token: None,
        }
    }
}

/// Errors produced by [`TuiWsClient`].
#[derive(Debug, thiserror::Error)]
pub enum TuiWsError {
    /// The WebSocket dial or handshake failed.
    #[error("websocket connect failed: {0}")]
    Connect(#[source] Box<tokio_tungstenite::tungstenite::Error>),

    /// Sending a command frame over the socket failed.
    #[error("websocket send failed: {source}")]
    Send {
        #[source]
        source: Box<tokio_tungstenite::tungstenite::Error>,
    },

    /// Serializing a command payload to JSON failed.
    #[error("failed to serialize websocket payload: {0}")]
    Payload(String),
}

// ---------------------------------------------------------------------------
// TuiWsSender
// ---------------------------------------------------------------------------

/// Handle for sending control commands to a connected [`TuiWsClient`].
///
/// Cloning the handle shares the same underlying connection. Sends never
/// block: commands are queued in an unbounded in-memory channel and flushed
/// to the socket as fast as the transport allows. Commands are sent
/// fire-and-forget: if the client has been shut down, the command is
/// silently dropped.
#[derive(Clone, Debug)]
pub struct TuiWsSender {
    tx: mpsc::UnboundedSender<WsCommand>,
}

impl TuiWsSender {
    /// Send a command to the daemon over the WebSocket connection.
    ///
    /// If the client task has already shut down, the command is silently
    /// dropped.
    pub fn send(&self, command: WsCommand) {
        let _ = self.tx.send(command);
    }
}

/// Test-only construction of a [`TuiWsSender`] from a raw channel, so that
/// modules outside of `client` (for example `app`) can inject a sender in
/// their unit tests.
#[cfg(test)]
impl TuiWsSender {
    pub fn test_new(tx: mpsc::UnboundedSender<WsCommand>) -> Self {
        Self { tx }
    }
}

// ---------------------------------------------------------------------------
// TuiWsClient
// ---------------------------------------------------------------------------

/// A WebSocket client streaming daemon events into the TUI.
///
/// [`TuiWsClient::connect`] dials the daemon, performs the WebSocket
/// handshake, optionally subscribes to `session_id`, and spawns a background
/// task that reads frames, parses them as [`WsServerMessage`], and pushes
/// them onto an internal channel. [`next`](Self::next) yields the next
/// inbound message. Outbound commands are sent through [`TuiWsSender`].
///
/// The connection is re-established automatically after a disconnect, using
/// `reconnect_interval` as the backoff. Reads and writes are performed by a
/// single task (tungstenite 0.26 does not expose a [`split`](futures_util::stream::StreamExt::split)
/// for [`WebSocketStream`](tokio_tungstenite::WebSocketStream)), so a frame
/// and a command are never processed concurrently — a distinction that is
/// invisible at the latency scales relevant to a TUI.
#[derive(Debug)]
pub struct TuiWsClient {
    rx: mpsc::UnboundedReceiver<WsServerMessage>,
    cmd_tx: mpsc::UnboundedSender<WsCommand>,
    _task: tokio::task::JoinHandle<()>,
}

impl TuiWsClient {
    /// Connect to the daemon and start the read/reconnect loop.
    ///
    /// Connection attempts are retried forever with `reconnect_interval`
    /// backoff, so this method only returns once a connection has been
    /// established. Callers that need to detect a dead daemon should time out
    /// the first [`next`](Self::next) instead.
    pub async fn connect(config: WsClientConfig) -> Result<Self, TuiWsError> {
        let (msg_tx, msg_rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        let task = {
            let config = config.clone();
            tokio::spawn(run_connection_loop(config, cmd_rx, msg_tx))
        };

        Ok(Self {
            rx: msg_rx,
            cmd_tx,
            _task: task,
        })
    }

    /// Return a cheaply cloned handle for sending commands to the daemon.
    pub fn sender(&self) -> TuiWsSender {
        TuiWsSender {
            tx: self.cmd_tx.clone(),
        }
    }

    /// Yield the next inbound server message. Returns `None` only when the
    /// client task has shut down (for example after [`TuiWsClient`] was
    /// dropped).
    pub async fn next(&mut self) -> Option<WsServerMessage> {
        self.rx.recv().await
    }

    /// Try to receive the next inbound server message without awaiting.
    ///
    /// Drains any messages buffered in the channel, allowing the caller to
    /// batch updates before triggering expensive redraws.
    pub fn try_next(&mut self) -> Result<WsServerMessage, tokio::sync::mpsc::error::TryRecvError> {
        self.rx.try_recv()
    }

    /// Create an in-memory client for testing message draining and dispatching.
    #[doc(hidden)]
    pub fn test_channel() -> (
        mpsc::UnboundedSender<WsServerMessage>,
        Self,
        mpsc::UnboundedReceiver<WsCommand>,
    ) {
        let (msg_tx, msg_rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let client = Self {
            rx: msg_rx,
            cmd_tx,
            _task: tokio::spawn(async {}),
        };
        (msg_tx, client, cmd_rx)
    }
}

impl Stream for TuiWsClient {
    type Item = WsServerMessage;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.rx).poll_recv(cx)
    }
}

// ---------------------------------------------------------------------------
// Internal loop
// ---------------------------------------------------------------------------

/// One observed event in the read/write alternation.
#[derive(Debug)]
enum FrameEvent {
    /// A text frame arrived from the server.
    Text(String),
    /// The socket closed (cleanly or with an error): the outer loop should
    /// reconnect.
    Closed,
    /// The socket delivered a non-text frame (binary, ping, pong): ignore it.
    Ignored,
    /// A command arrived from the TUI through the command channel.
    Command(Option<WsCommand>),
}

/// Whether [`run_once`] ended because the socket closed or because the
/// command channel closed (all [`TuiWsSender`] handles were dropped).
#[derive(Debug)]
enum ConnectionOutcome {
    /// The socket closed: the outer loop should reconnect.
    Reconnect,
    /// The command channel closed: the client was shut down; stop
    /// reconnecting.
    Shutdown,
}

/// Run the read/reconnect loop until the command channel closes.
async fn run_connection_loop(
    config: WsClientConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<WsCommand>,
    msg_tx: mpsc::UnboundedSender<WsServerMessage>,
) {
    let mut pending_messages = VecDeque::new();
    let mut current_session_id = config.session_id;
    loop {
        // All senders were dropped: the TUI no longer needs this connection.
        if cmd_rx.is_closed() {
            return;
        }
        match run_once(
            &config,
            &mut current_session_id,
            &mut cmd_rx,
            &msg_tx,
            &mut pending_messages,
        )
        .await
        {
            Ok(ConnectionOutcome::Reconnect) => {
                tracing::warn!(
                    url = %config.url,
                    "websocket connection closed; reconnecting in {:?}",
                    config.reconnect_interval
                );
                tokio::time::sleep(config.reconnect_interval).await;
            }
            Ok(ConnectionOutcome::Shutdown) => return,
            Err(error) => {
                tracing::warn!(
                    %error,
                    url = %config.url,
                    "websocket error; reconnecting in {:?}",
                    config.reconnect_interval
                );
                tokio::time::sleep(config.reconnect_interval).await;
            }
        }
    }
}

/// Drive one connection until the socket or command channel closes.
///
/// tungstenite 0.26 does not split [`WebSocketStream`](tokio_tungstenite::WebSocketStream),
/// so one task owns the socket and alternates between reading frames and
/// draining commands: [`tokio::select!`] observes which side is ready, and
/// the actual socket access happens afterwards, so both sides never borrow
/// the socket at once.
async fn run_once(
    config: &WsClientConfig,
    current_session_id: &mut Option<SessionId>,
    cmd_rx: &mut mpsc::UnboundedReceiver<WsCommand>,
    msg_tx: &mpsc::UnboundedSender<WsServerMessage>,
    pending_messages: &mut VecDeque<(mahcode_core::MessageId, WsCommand)>,
) -> Result<ConnectionOutcome, TuiWsError> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let mut request = config
        .url
        .as_str()
        .into_client_request()
        .map_err(|error| TuiWsError::Connect(Box::new(error)))?;

    if let Some(token) = &config.auth_token {
        let auth_val = format!("Bearer {token}");
        if let Ok(header) = auth_val.parse() {
            request.headers_mut().insert(
                tokio_tungstenite::tungstenite::http::header::AUTHORIZATION,
                header,
            );
        }
    }

    let (stream, _response) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|error| TuiWsError::Connect(Box::new(error)))?;
    let mut stream = stream;

    // Automatically subscribe upon connect, so the server acknowledges the
    // subscription and the client transitions to connected state.
    let command = WsCommand::Subscribe {
        session_id: *current_session_id,
    };
    let payload =
        serde_json::to_string(&command).map_err(|error| TuiWsError::Payload(error.to_string()))?;
    stream
        .send(TungsteniteMessage::text(payload))
        .await
        .map_err(|error| TuiWsError::Send {
            source: Box::new(error),
        })?;

    let mut subscribed = false;
    loop {
        let event = tokio::select! {
            // Inbound frames from the daemon.
            frame = stream.next() => match frame {
                Some(Ok(TungsteniteMessage::Text(payload))) => {
                    FrameEvent::Text(payload.to_string())
                }
                Some(Ok(TungsteniteMessage::Close(_))) | None => FrameEvent::Closed,
                Some(Ok(_)) => FrameEvent::Ignored, // binary frames, pings, pongs
                Some(Err(_)) => FrameEvent::Closed,
            },
            // Outbound commands from the TUI. Cancel is control traffic and
            // must pass while durable messages or steers await acknowledgement.
            command = cmd_rx.recv(), if subscribed => FrameEvent::Command(command),
        };

        match event {
            FrameEvent::Text(payload) => {
                if let Ok(message) = serde_json::from_str::<WsServerMessage>(&payload) {
                    let accepted_id = match &message {
                        WsServerMessage::MessageAccepted { message_id } => Some(*message_id),
                        WsServerMessage::MessagesAccepted { batch_id } => Some(*batch_id),
                        WsServerMessage::SteerAccepted { steer_id }
                        | WsServerMessage::SteerRejected { steer_id, .. } => Some(*steer_id),
                        _ => None,
                    };
                    if let Some(accepted_id) = accepted_id {
                        let was_front = pending_messages
                            .front()
                            .is_some_and(|(id, _)| *id == accepted_id);
                        pending_messages.retain(|(id, _)| *id != accepted_id);
                        if was_front {
                            if let Some((_, command)) = pending_messages.front() {
                                let payload = serde_json::to_string(command)
                                    .map_err(|error| TuiWsError::Payload(error.to_string()))?;
                                if stream
                                    .send(TungsteniteMessage::text(payload))
                                    .await
                                    .is_err()
                                {
                                    return Ok(ConnectionOutcome::Reconnect);
                                }
                            }
                        }
                    }
                    if matches!(&message, WsServerMessage::Subscribed { .. }) && !subscribed {
                        subscribed = true;
                        if let Some((_, command)) = pending_messages.front() {
                            let payload = serde_json::to_string(command)
                                .map_err(|error| TuiWsError::Payload(error.to_string()))?;
                            if stream
                                .send(TungsteniteMessage::text(payload))
                                .await
                                .is_err()
                            {
                                return Ok(ConnectionOutcome::Reconnect);
                            }
                        }
                    }
                    let _ = msg_tx.send(message);
                } else {
                    tracing::warn!(payload = %payload, "unparseable websocket message");
                }
            }
            FrameEvent::Closed => return Ok(ConnectionOutcome::Reconnect),
            FrameEvent::Ignored => {}
            FrameEvent::Command(Some(command)) => {
                match &command {
                    WsCommand::Subscribe { session_id } => {
                        *current_session_id = *session_id;
                    }
                    WsCommand::SendMessage { session_id, .. }
                    | WsCommand::SendMessages { session_id, .. } => {
                        *current_session_id = Some(*session_id);
                    }
                    _ => {}
                }
                if matches!(&command, WsCommand::Cancel { .. }) {
                    let payload = serde_json::to_string(&command)
                        .map_err(|error| TuiWsError::Payload(error.to_string()))?;
                    if stream
                        .send(TungsteniteMessage::text(payload))
                        .await
                        .is_err()
                    {
                        return Ok(ConnectionOutcome::Reconnect);
                    }
                    continue;
                }

                let (command, acknowledgment_id) = match command {
                    WsCommand::SendMessage {
                        session_id,
                        content,
                        model,
                        message_id,
                    } => {
                        let message_id = message_id.unwrap_or_else(mahcode_core::MessageId::new);
                        let command = WsCommand::SendMessage {
                            session_id,
                            content,
                            model,
                            message_id: Some(message_id),
                        };
                        (command, Some(message_id))
                    }
                    WsCommand::SendMessages {
                        session_id,
                        batch_id,
                        messages,
                        model,
                    } => {
                        let command = WsCommand::SendMessages {
                            session_id,
                            batch_id,
                            messages,
                            model,
                        };
                        (command, Some(batch_id))
                    }
                    WsCommand::Steer {
                        session_id,
                        steer_id,
                        content,
                    } => {
                        let command = WsCommand::Steer {
                            session_id,
                            steer_id,
                            content,
                        };
                        (command, Some(steer_id))
                    }
                    command => (command, None),
                };
                let was_empty = pending_messages.is_empty();
                if let Some(id) = acknowledgment_id {
                    pending_messages.push_back((id, command.clone()));
                }
                // Durable prompts and steers remain FIFO until acknowledged.
                // Other commands still flow while that queue is occupied;
                // Cancel is handled above so it can interrupt immediately.
                let should_send = acknowledgment_id.is_none() || was_empty;
                if should_send {
                    let payload = serde_json::to_string(&command)
                        .map_err(|error| TuiWsError::Payload(error.to_string()))?;
                    if stream
                        .send(TungsteniteMessage::text(payload))
                        .await
                        .is_err()
                    {
                        return Ok(ConnectionOutcome::Reconnect); // socket died: reconnect
                    }
                }
            }
            FrameEvent::Command(None) => return Ok(ConnectionOutcome::Shutdown),
        }
    }
}
