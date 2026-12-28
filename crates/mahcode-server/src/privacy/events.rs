//! The app's WebSocket while a bot is private.
//!
//! Every message a connection is about to send passes [`filter`], whatever
//! produced it. For a hidden session only what says how the bot is doing gets
//! through; a new [`SystemEvent`] does not compile until it is placed here.

use mahcode_core::{SessionId, SystemEvent};

use crate::AppState;
use crate::ws::{ClientCommand, ServerMessage};
use crate::ws_events::event_session_id;

use super::{Hidden, PLACEHOLDER, redact};

/// The message to send instead of `payload`; `None` sends nothing.
pub(crate) fn filter(state: &AppState, payload: String) -> Option<String> {
    let hidden = Hidden::from_app(&state.db);
    if hidden.is_empty() {
        return Some(payload);
    }
    // What cannot be read cannot be checked.
    let message = serde_json::from_str::<ServerMessage>(&payload).ok()?;
    let message = match message {
        ServerMessage::Event(event) => ServerMessage::Event(event_for_app(&hidden, event)?),
        ServerMessage::PermissionRequested {
            session_id,
            prompt_session_id,
            ..
        } if hidden.session(session_id) || hidden.session(prompt_session_id) => return None,
        _ => return Some(payload),
    };
    serde_json::to_string(&message).ok()
}

fn event_for_app(hidden: &Hidden, mut event: SystemEvent) -> Option<SystemEvent> {
    use SystemEvent as E;

    // Events that are about no single session.
    match &mut event {
        E::WorkspaceCreated { workspace } | E::WorkspaceUpdated { workspace } => {
            redact::workspaces(hidden, workspace);
        }
        E::SessionCombineUpdated {
            session_ids, error, ..
        } if any_hidden(hidden, session_ids) => *error = None,
        E::SessionCombineRetry {
            session_ids, error, ..
        } if any_hidden(hidden, session_ids) => error.clear(),
        _ => {}
    }

    let session = event_session_id(&event);
    let Some(session) = session.filter(|id| hidden.session(*id)) else {
        if let E::UserMessageAdded {
            content,
            origin_session_id: Some(origin),
            origin_title,
            ..
        } = &mut event
            && hidden.session(*origin)
        {
            *content = PLACEHOLDER.into();
            *origin_title = None;
        }
        if let E::WaitingMessagesChanged { messages, .. } = &mut event {
            for message in messages {
                if message.origin_session_id.is_some_and(|origin| hidden.session(origin)) {
                    message.content = PLACEHOLDER.into();
                    message.origin_title = None;
                }
            }
        }
        return Some(event);
    };
    for_hidden(hidden, session, event)
}

fn any_hidden(hidden: &Hidden, sessions: &[SessionId]) -> bool {
    sessions.iter().any(|id| hidden.session(*id))
}

/// What of an event of a hidden session still reaches the app.
fn for_hidden(hidden: &Hidden, session: SessionId, mut event: SystemEvent) -> Option<SystemEvent> {
    use SystemEvent as E;

    match &mut event {
        // Status, settings, usage and housekeeping.
        E::SessionCreated { .. }
        | E::SessionStatusChanged { .. }
        | E::SessionIdle { .. }
        | E::SessionDeleted { .. }
        | E::SessionMetadataChanged { .. }
        | E::SessionModelChanged { .. }
        | E::SessionHistoryChanged { .. }
        | E::SessionMigrationStarted { .. }
        | E::SessionMigrationFinished { .. }
        | E::SessionHandoffStarted { .. }
        | E::WatchdogStatus { .. }
        | E::ProjectCompactionSettings { .. }
        | E::StepProgress { .. }
        | E::TurnCompleted { .. }
        | E::CompactionStarted { .. }
        | E::UtilityQueued { .. }
        | E::BotContextUpdateStarted { .. }
        | E::BotContextChanged { .. }
        | E::BotAccessChanged { .. }
        | E::AutomationUpdated { .. }
        | E::AutomationRun { .. } => {}
        E::SessionReadChanged { unread, .. } => *unread = false,
        E::SessionRenamed { title, .. } => *title = hidden.title(session)?,
        E::CompactionCompleted { summary, .. } => *summary = None,
        E::BotContextProgress { retry, .. } => *retry = None,
        E::BotContextUpdateFinished { error, .. } => *error = None,
        E::SessionHandoffFinished { error, .. } => *error = None,
        // The chat itself and everything that quotes it.
        E::WaitingMessagesChanged { .. }
        | E::TokenDelta { .. }
        | E::ProviderRetry { .. }
        | E::ToolCallPending { .. }
        | E::ToolStarted { .. }
        | E::ToolCompleted { .. }
        | E::SubagentSpawned { .. }
        | E::SubagentCompleted { .. }
        | E::QuestionRequested { .. }
        | E::WatchdogThinkingDelta { .. }
        | E::WatchdogMessage { .. }
        | E::ErrorOccurred { .. }
        | E::ThinkingDelta { .. }
        | E::ProcessStarted { .. }
        | E::ProcessOutput { .. }
        | E::ProcessFinished { .. }
        | E::UserMessageAdded { .. }
        | E::MessageAdded { .. }
        | E::SessionSummaryProgress { .. }
        | E::UtilityRetry { .. } => return None,
        // About no session, so never here.
        E::WorkspaceCreated { .. }
        | E::WorkspaceUpdated { .. }
        | E::WorkspaceDeleted { .. }
        | E::UiStateChanged { .. }
        | E::WorkspaceLayoutChanged { .. }
        | E::UsageUpdated { .. }
        | E::MailboxChanged { .. }
        | E::BotAvatarAnimate { .. }
        | E::SessionCombineUpdated { .. }
        | E::SessionCombineRemoved { .. }
        | E::SessionCombineRetry { .. }
        | E::SessionCombineQueued { .. }
        | E::ReflectionStarted { .. }
        | E::ReflectionFinished { .. } => {}
    }
    Some(event)
}

/// The answer to a command that would write into a hidden chat.
pub(crate) fn refuse(state: &AppState, command: &ClientCommand) -> Option<ServerMessage> {
    use ClientCommand as C;
    let (session, steer) = match command {
        C::SendMessage { session_id, .. }
        | C::SendMessages { session_id, .. }
        | C::AnswerQuestion { session_id, .. }
        | C::AnswerPermission { session_id, .. }
        | C::ForceSteer { session_id, .. }
        | C::RemoveWaiting { session_id, .. } => (*session_id, None),
        C::Steer {
            session_id,
            steer_id,
            ..
        } => (*session_id, Some(*steer_id)),
        C::Ping
        | C::Subscribe { .. }
        | C::Watch { .. }
        | C::Cancel { .. }
        | C::Compact { .. }
        | C::SetWatchdogEnabled { .. } => return None,
    };
    if !Hidden::from_app(&state.db).session(session) {
        return None;
    }
    Some(match steer {
        Some(steer_id) => ServerMessage::SteerRejected {
            steer_id,
            reason: PLACEHOLDER.into(),
        },
        None => ServerMessage::Error {
            message: PLACEHOLDER.into(),
        },
    })
}

/// Tell open apps that what `session` shows has changed.
pub(crate) fn announce(state: &AppState, session: SessionId) {
    let title = state
        .db
        .get_session(&session)
        .ok()
        .flatten()
        .and_then(|record| record.title);
    if let Some(title) = title {
        let _ = state.event_bus.publish(SystemEvent::SessionRenamed {
            session_id: session,
            title,
        });
    }
    let _ = state
        .event_bus
        .publish(SystemEvent::SessionHistoryChanged {
            session_id: session,
        });
}
