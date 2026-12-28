//! Which connections a [`SystemEvent`] is for.

use mahcode_core::{SessionId, SystemEvent};

/// Whether `event` goes to every client, whatever sessions it watches.
pub(crate) fn is_global_event(event: &SystemEvent) -> bool {
    matches!(
        event,
        SystemEvent::SessionCreated { .. }
            | SystemEvent::SessionRenamed { .. }
            | SystemEvent::SessionStatusChanged { .. }
            | SystemEvent::CompactionStarted { .. }
            | SystemEvent::CompactionCompleted { .. }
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
            | SystemEvent::MailboxChanged { .. }
            | SystemEvent::BotAvatarAnimate { .. }
    )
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
        | SystemEvent::BotAccessChanged { session_id, .. }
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
        | SystemEvent::MessageAdded { session_id, .. }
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
        | SystemEvent::MailboxChanged { .. }
        | SystemEvent::BotAvatarAnimate { .. }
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
