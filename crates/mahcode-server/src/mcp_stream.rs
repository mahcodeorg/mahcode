//! Streaming notification support for MCP `send_message` calls.
//!
//! Translates [`mahcode_core::SystemEvent`]s for a target session into
//! JSON-RPC 2.0 `notifications/session_stream` payloads with monotonically
//! increasing per-call sequence numbers, and scopes the event-bus listener
//! lifetime to the call via [`StreamGuard`].

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mahcode_core::{SessionId, SystemEvent};
use serde_json::{Map, Value};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

/// JSON-RPC notification method emitted for streamed session events.
pub const NOTIFICATION_METHOD: &str = "notifications/session_stream";

/// Per-call notification sink carrying the originating JSON-RPC `request_id`
/// and a shared monotonic sequence counter.
#[derive(Clone, Debug)]
pub struct StreamSink {
    tx: mpsc::UnboundedSender<Value>,
    request_id: Value,
    seq: Arc<AtomicU64>,
}

impl StreamSink {
    /// Create a new sink forwarding notifications to `tx` tagged with `request_id`.
    pub fn new(tx: mpsc::UnboundedSender<Value>, request_id: Value) -> Self {
        Self {
            tx,
            request_id,
            seq: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Emit a single `notifications/session_stream` notification.
    ///
    /// Returns `false` if the receiver has been dropped.
    pub fn emit(&self, session_id: SessionId, event_type: &str, mut fields: Map<String, Value>) -> bool {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        let mut params = Map::new();
        params.insert("session_id".into(), Value::String(session_id.to_string()));
        params.insert("request_id".into(), self.request_id.clone());
        params.insert("seq".into(), Value::from(seq));
        params.insert("type".into(), Value::String(event_type.to_string()));
        params.append(&mut fields);

        let notification = serde_json::json!({
            "jsonrpc": "2.0",
            "method": NOTIFICATION_METHOD,
            "params": Value::Object(params),
        });
        self.tx.send(notification).is_ok()
    }

    /// Emit the terminal `turn_done` notification right before the final response.
    pub fn emit_turn_done(
        &self,
        session_id: SessionId,
        status: &Value,
        error: Option<&Value>,
        timed_out: bool,
    ) -> bool {
        let mut fields = Map::new();
        fields.insert("status".into(), status.clone());
        if let Some(err) = error.filter(|v| !v.is_null()) {
            fields.insert("error".into(), err.clone());
        }
        fields.insert("timed_out".into(), Value::Bool(timed_out));
        self.emit(session_id, "turn_done", fields)
    }
}

/// Abort-on-drop guard scoping the event-bus listener task to a single MCP call.
pub struct StreamGuard {
    stop_tx: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl StreamGuard {
    /// Signal the listener task to drain any buffered events and exit, then
    /// await its completion so no further events can race with `turn_done`.
    pub async fn stop(mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.await;
        }
    }
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        let _ = self.stop_tx.take();
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

/// Map a [`SystemEvent`] for `target_session` into `(event_type, fields)`.
///
/// Updates `tool_names` on `ToolStarted` so subsequent `ToolCompleted` events
/// (which do not carry `tool_name`) can still report it. Events for any other
/// session are ignored.
pub fn map_system_event(
    event: &SystemEvent,
    target_session: SessionId,
    include_thinking: bool,
    tool_names: &mut HashMap<String, String>,
) -> Option<(&'static str, Map<String, Value>)> {
    match event {
        SystemEvent::TokenDelta {
            session_id, delta, ..
        } if *session_id == target_session => {
            let mut fields = Map::new();
            fields.insert("delta".into(), Value::String(delta.clone()));
            Some(("text_delta", fields))
        }
        SystemEvent::ThinkingDelta {
            session_id, delta, ..
        } if *session_id == target_session && include_thinking => {
            let mut fields = Map::new();
            fields.insert("delta".into(), Value::String(delta.clone()));
            Some(("thinking_delta", fields))
        }
        SystemEvent::ToolStarted {
            session_id,
            call_id,
            tool_name,
            ..
        } if *session_id == target_session => {
            tool_names.insert(call_id.clone(), tool_name.clone());
            let mut fields = Map::new();
            fields.insert("tool_name".into(), Value::String(tool_name.clone()));
            fields.insert("call_id".into(), Value::String(call_id.clone()));
            Some(("tool_start", fields))
        }
        SystemEvent::ToolCompleted {
            session_id,
            call_id,
            is_error,
            ..
        } if *session_id == target_session => {
            let tool_name = tool_names.remove(call_id).unwrap_or_default();
            let mut fields = Map::new();
            fields.insert("tool_name".into(), Value::String(tool_name));
            fields.insert("call_id".into(), Value::String(call_id.clone()));
            fields.insert("is_error".into(), Value::Bool(*is_error));
            Some(("tool_end", fields))
        }
        _ => None,
    }
}

/// Spawn a background task reading from `rx` and forwarding mapped events to `sink`.
pub fn spawn_stream_listener(
    mut rx: broadcast::Receiver<SystemEvent>,
    target_session: SessionId,
    sink: StreamSink,
    include_thinking: bool,
) -> StreamGuard {
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let mut tool_names = HashMap::new();
        loop {
            tokio::select! {
                biased;
                recv = rx.recv() => {
                    match recv {
                        Ok(event) => {
                            if let Some((kind, fields)) =
                                map_system_event(&event, target_session, include_thinking, &mut tool_names)
                                && !sink.emit(target_session, kind, fields)
                            {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = &mut stop_rx => {
                    loop {
                        match rx.try_recv() {
                            Ok(event) => {
                                if let Some((kind, fields)) =
                                    map_system_event(&event, target_session, include_thinking, &mut tool_names)
                                    && !sink.emit(target_session, kind, fields)
                                {
                                    break;
                                }
                            }
                            Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
                            Err(
                                broadcast::error::TryRecvError::Empty
                                | broadcast::error::TryRecvError::Closed,
                            ) => break,
                        }
                    }
                    break;
                }
            }
        }
    });
    StreamGuard {
        stop_tx: Some(stop_tx),
        handle: Some(handle),
    }
}

#[cfg(test)]
#[path = "mcp_stream_tests.rs"]
mod tests;
