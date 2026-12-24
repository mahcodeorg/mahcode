//! Server messages that a WebSocket connection sends to its own client.

use mahcode_core::MessageId;

use crate::permissions::PermissionPrompt;
use crate::ws::ServerMessage;
use crate::ws_outbox::WsOutbox;

pub(crate) fn send_permission_prompt(out_tx: &WsOutbox, prompt: PermissionPrompt) -> bool {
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

/// Serialize `message` to JSON and hand it to the connection's queue.
///
/// Returns `false` when the connection no longer takes messages.
pub(crate) fn send_json(out_tx: &WsOutbox, message: ServerMessage) -> bool {
    serde_json::to_string(&message)
        .ok()
        .and_then(|payload| out_tx.send(payload).ok())
        .is_some()
}

pub(crate) fn send_message_accepted(out_tx: &WsOutbox, message_id: MessageId) {
    send_json(out_tx, ServerMessage::MessageAccepted { message_id });
}

pub(crate) fn send_messages_accepted(out_tx: &WsOutbox, batch_id: MessageId) {
    send_json(out_tx, ServerMessage::MessagesAccepted { batch_id });
}

/// Report a settled steer to the client that sent it.
pub(crate) fn send_steer_outcome(
    out_tx: &WsOutbox,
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
