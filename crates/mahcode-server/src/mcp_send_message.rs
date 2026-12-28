//! MCP `send_message`: deliver a user message to a session.
//!
//! A message to a busy session is injected into the running turn (the
//! runner sees it at its next step boundary) instead of being queued as a
//! separate turn, so an external orchestrator's corrections land while the
//! agent is still working. If the turn finishes before it can take the
//! message, it falls back to a new turn so nothing is lost.

use std::str::FromStr;
use std::time::Duration;

use tokio::time::Instant;

use mahcode_core::{MessageId, SessionId};
use serde_json::Value;

use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::message_origin::{register_automation_via, register_pending_origin};
use crate::mcp_stream::{StreamSink, spawn_stream_listener};
use crate::routes::AppState;
use crate::session_launch::spawn_user_turn_with_ticket;
use crate::session_steer::{SteerOutcome, SteerStart, begin_steer};
use crate::turn_queue::QueuedTurn;

/// Tool description shown to MCP clients.
pub(crate) const DESCRIPTION: &str = "Send a user message or prompt to a session. If the session is idle this starts an agent turn. If the session is busy (mid-turn), the message is by default injected into the RUNNING turn: the agent sees it at its next step (after the current model response / tool calls) instead of in a separate turn that runs afterwards. It does not cancel running tools, so a long command delays it. If the turn ends before it can take the message, a new turn is started with it (same message_id) so the message is never lost; a stop issued meanwhile discards it. The response's `delivery` says what happened: \"steered\" (injected into the running turn), \"started\" (new turn started) or \"queued\" (new turn waiting for another turn to release the session). wait=true (or wait_for_session afterwards) blocks until the session is idle again; do not poll get_session_status. Set stream=true with wait=true (over a streaming transport) to receive incremental notifications/session_stream updates before the final result.";

/// JSON schema for the tool's arguments.
pub(crate) fn input_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "session_id": { "type": "string", "description": "Session UUID to send the prompt to." },
            "content": { "type": "string", "description": "User prompt or instruction content." },
            "model": { "type": "string", "description": "Optional model override for a newly started turn (ignored when the message steers a running turn). Append an effort with `#`, e.g. `provider/model#medium`." },
            "mode": {
                "type": "string",
                "enum": ["auto", "steer", "queue"],
                "description": "Delivery mode. \"auto\" (default): inject into the running turn if the session is busy, else start a new turn. \"steer\": only inject into a running turn; returns an error (and sends nothing) if no turn is running. As in auto, a steer that the turn ends before taking is started as a new turn. \"queue\": always start a separate new turn, which waits for any running turn to finish first."
            },
            "wait": { "type": "boolean", "description": "Block until the agent turn finishes (idle) or asks a question, like wait_for_session (defaults to false). For a steered message this waits for the running turn that received it." },
            "stream": { "type": "boolean", "description": "Stream incremental session events as notifications/session_stream while waiting (defaults to false; only takes effect when wait=true and the transport supports streaming)." },
            "include_thinking": { "type": "boolean", "description": "Include model thinking_delta notifications when stream=true (defaults to false)." },
            "timeout_ms": { "type": "number", "description": "Maximum timeout in milliseconds if wait is true (defaults to 60000, max 600000)." },
            "timeout_seconds": { "type": "number", "description": "Maximum timeout in seconds if wait is true (defaults to 60, max 600)." }
        },
        "required": ["session_id", "content"]
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Steer,
    Queue,
}

fn parse_mode(arguments: &serde_json::Map<String, Value>) -> Result<Mode, MethodError> {
    match arguments.get("mode").and_then(Value::as_str) {
        None | Some("auto") => Ok(Mode::Auto),
        Some("steer") => Ok(Mode::Steer),
        Some("queue") => Ok(Mode::Queue),
        Some(other) => Err((
            ERR_INVALID_PARAMS,
            format!("invalid mode `{other}`: expected \"auto\", \"steer\" or \"queue\""),
            None,
        )),
    }
}

pub(crate) async fn handle_send_message(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
    stream_sink: Option<StreamSink>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;
    if state
        .db
        .get_session(&session_id)
        .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?
        .is_none()
    {
        return Err((
            ERR_INVALID_PARAMS,
            format!("session not found: {session_id}"),
            None,
        ));
    }

    let content = require_str(arguments, "content")?.to_string();
    let mode = parse_mode(arguments)?;
    let model = arguments
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    let wait = arguments
        .get("wait")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stream = arguments
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let include_thinking = arguments
        .get("include_thinking")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let timeout_ms = arguments
        .get("timeout_ms")
        .and_then(Value::as_u64)
        .or_else(|| {
            arguments
                .get("timeout_seconds")
                .or_else(|| arguments.get("timeout"))
                .and_then(Value::as_u64)
                .map(|s| s.saturating_mul(1000))
        })
        .unwrap_or(60_000)
        .min(600_000);

    // Subscribe before delivering the message so early deltas are never missed.
    // A Project Bot never blocks: it is woken when the session ends.
    let bot = crate::bot_wait::bot_caller(state, caller).filter(|_| wait);
    let wait = wait && bot.is_none();
    let active_stream = if wait && stream { stream_sink } else { None };
    let stream_guard = active_stream.as_ref().map(|sink| {
        spawn_stream_listener(
            state.event_bus.subscribe(),
            session_id,
            sink.clone(),
            include_thinking,
        )
    });

    let message_id = MessageId::new();
    if let Some(origin) = caller.filter(|origin| *origin != session_id) {
        register_pending_origin(message_id, origin);
        register_automation_via(state, message_id, Some(origin));
    }
    let started = Instant::now();
    // Watch before delivering, so even a very short turn is reported.
    let note = bot
        .map(|bot| crate::bot_wait::arrange_wake(state, bot, session_id))
        .transpose()?;
    let after = match (bot, note) {
        (Some(bot), Some((_, true))) => After::Rewatch(bot),
        _ if wait => After::Wait(Duration::from_millis(timeout_ms)),
        _ => After::Return,
    };
    let delivery = deliver(state, session_id, message_id, content, model, mode, after).await;
    if delivery.is_err()
        && let Some(bot) = bot
    {
        let _ = state.db.take_bot_wake(bot, session_id);
    }
    let delivery = delivery?;
    if let Some((note, _)) = note {
        return Ok(serde_json::json!({
            "session_id": session_id,
            "message_id": message_id,
            "status": "running",
            "processing": true,
            "delivery": delivery,
            "note": note,
        }));
    }

    if wait {
        if delivery != "steered" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let remaining_ms = timeout_ms.saturating_sub(elapsed);
        let wait_result =
            crate::mcp_tools::wait_session_until_idle(state, session_id, remaining_ms).await;
        if let Some(guard) = stream_guard {
            guard.stop().await;
        }
        match wait_result {
            Ok(mut report) => {
                if let Some(object) = report.as_object_mut() {
                    object.insert("message_id".into(), serde_json::json!(message_id));
                    object.insert("delivery".into(), Value::from(delivery));
                }
                if let Some(sink) = active_stream {
                    let status = report.get("status").cloned().unwrap_or(Value::Null);
                    let error = report.get("error");
                    let timed_out = report
                        .get("timed_out")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    sink.emit_turn_done(session_id, &status, error, timed_out);
                }
                return Ok(report);
            }
            Err((code, message, data)) => {
                if let Some(sink) = active_stream {
                    let status = Value::String("failed".into());
                    let err_val = Value::String(message.clone());
                    sink.emit_turn_done(session_id, &status, Some(&err_val), false);
                }
                return Err((code, message, data));
            }
        }
    }

    Ok(serde_json::json!({
        "session_id": session_id,
        "message_id": message_id,
        "status": "accepted",
        "delivery": delivery,
    }))
}

/// MCP `create_session` with an optional `prompt`: the prompt becomes the new
/// session's first user message, stamped with the calling session (header or
/// `parent_session_id`) as its origin so the UI can label it a task.
pub(crate) async fn create_session_with_prompt(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, MethodError> {
    create_session_configured(state, arguments, caller, |_| Ok(())).await
}

/// [`create_session_with_prompt`], running `configure` on the new session
/// before its prompt is delivered.
pub(crate) async fn create_session_configured(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
    caller: Option<SessionId>,
    configure: impl FnOnce(SessionId) -> Result<(), MethodError> + Send,
) -> Result<Value, MethodError> {
    let mut created = crate::mcp_tools::handle_create_session(state, arguments).await?;
    if let Some(new_id) = created
        .get("id")
        .and_then(Value::as_str)
        .and_then(|raw| SessionId::from_str(raw).ok())
    {
        // What a restricted session starts stays restricted, before it runs.
        if let Some(policy) = caller.and_then(|id| crate::personal::policy_for(&state.db, id)) {
            state
                .db
                .restrict_session(&new_id, &policy.bot_id)
                .map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))?;
        }
        configure(new_id)?;
    }
    crate::bot_wait::adopt(state, caller, arguments, &mut created)?;
    let prompt = arguments
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let (Some(prompt), Some(new_id)) = (
        prompt,
        created
            .get("id")
            .and_then(Value::as_str)
            .and_then(|raw| SessionId::from_str(raw).ok()),
    ) else {
        return Ok(created);
    };
    let origin = caller.or_else(|| {
        arguments
            .get("parent_session_id")
            .and_then(Value::as_str)
            .and_then(|raw| SessionId::from_str(raw.trim()).ok())
    });
    let message_id = MessageId::new();
    if let Some(origin) = origin {
        register_pending_origin(message_id, origin);
        register_automation_via(state, message_id, Some(origin));
    }
    let model = arguments.get("model").and_then(Value::as_str).map(str::to_string);
    let delivery = deliver(
        state,
        new_id,
        message_id,
        prompt.to_string(),
        model,
        Mode::Queue,
        After::Return,
    )
    .await?;
    if let Some(object) = created.as_object_mut() {
        object.insert("message_id".into(), serde_json::json!(message_id));
        object.insert("delivery".into(), Value::from(delivery));
    }
    Ok(created)
}

/// What the caller does after handing over a message.
#[derive(Clone, Copy)]
enum After {
    Return,
    /// The caller waits this long at most.
    Wait(Duration),
    /// A bot's watch, renewed if a steer ends up as a turn of its own (the
    /// running turn's end has used it up by then).
    Rewatch(SessionId),
}

/// Deliver the message per `mode`; returns `steered`, `started` or `queued`.
///
/// A steer handed to the running turn is settled in a background task: the
/// runner only takes it at its next step boundary, which can be minutes away
/// (a long tool call), and the caller must not block on that unless it asked
/// to wait. If the turn ends without taking it, the task starts it as a new
/// turn under the same message id. The queue ticket is taken *before* the
/// hand-off, so a stop issued meanwhile discards that fallback turn too.
async fn deliver(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
    model: Option<String>,
    mode: Mode,
    after: After,
) -> Result<&'static str, MethodError> {
    let ticket = QueuedTurn::enter(&state.db, session_id);
    if mode != Mode::Queue {
        match begin_steer(state, session_id, message_id, content.clone(), false) {
            SteerStart::Done(SteerOutcome::Accepted) => return Ok("steered"),
            SteerStart::Done(_) if mode == Mode::Steer => {
                return Err((
                    ERR_INVALID_PARAMS,
                    format!(
                        "session {session_id} has no running turn to steer; use mode \"auto\" or \"queue\" to start a new turn"
                    ),
                    None,
                ));
            }
            SteerStart::Done(_) => {}
            SteerStart::Pending(pending) => {
                let state = state.clone();
                let settle = tokio::spawn(async move {
                    match pending.finish().await {
                        SteerOutcome::Accepted => "steered",
                        SteerOutcome::NoActiveTurn | SteerOutcome::Rejected(_) => {
                            if let After::Rewatch(bot) = after {
                                let _ = state.db.watch_session(bot, session_id);
                            }
                            start_turn(&state, session_id, message_id, content, model, ticket)
                        }
                    }
                });
                let After::Wait(budget) = after else {
                    return Ok("steered");
                };
                // Learn the real delivery when the caller waits; past the
                // budget the steer keeps settling in the background.
                return match tokio::time::timeout(budget, settle).await {
                    Ok(Ok(delivery)) => Ok(delivery),
                    Ok(Err(error)) => Err((
                        ERR_INTERNAL_ERROR,
                        format!("steer delivery failed: {error}"),
                        None,
                    )),
                    Err(_) => Ok("steered"),
                };
            }
        }
    }
    Ok(start_turn(
        state, session_id, message_id, content, model, ticket,
    ))
}

/// Deliver a daemon-authored message like MCP `send_message` in `auto`
/// mode: steer it into the running turn, else start (or queue) a new turn.
/// Returns `steered`, `started` or `queued`.
pub(crate) async fn deliver_auto(
    state: &AppState,
    session_id: SessionId,
    content: String,
) -> Result<&'static str, String> {
    deliver_auto_as(state, session_id, MessageId::new(), content).await
}

/// [`deliver_auto`] under a caller-chosen message id, so the caller can check
/// later that the message reached the transcript.
pub(crate) async fn deliver_auto_as(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
) -> Result<&'static str, String> {
    deliver(
        state,
        session_id,
        message_id,
        content,
        None,
        Mode::Auto,
        After::Return,
    )
    .await
    .map_err(|(_, message, _)| message)
}

/// Start `content` as a new turn; `queued` when another turn holds the lock.
fn start_turn(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
    model: Option<String>,
    ticket: QueuedTurn,
) -> &'static str {
    let busy = state.db.turn_lock(session_id).try_lock().is_err();
    spawn_user_turn_with_ticket(state, session_id, message_id, content, model, ticket);
    if busy { "queued" } else { "started" }
}

#[cfg(test)]
#[path = "mcp_send_message_tests.rs"]
mod tests;
