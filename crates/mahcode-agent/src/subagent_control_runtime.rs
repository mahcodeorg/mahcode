//! Runtime helpers for connecting existing subagent semantics to the shared
//! child-session supervisor.

use std::sync::Arc;
use std::time::Duration;

use mahcode_core::tool::ToolError;
use mahcode_core::{EventBus, Session, SessionId, SessionStatus, SystemEvent, ToolResult};

use super::result_sink::child_terminal_status;
use crate::SessionRunner;
use crate::child_control::{
    ChildControlHandle, ChildControlRegistry, ChildRunOutcome, ChildRunState,
};
use crate::runner::CancellationToken;
use crate::subagent::{BackgroundSubagentResult, BackgroundSubagentResultSink};

/// Register the runner while preserving the original session identity and
/// cancellation relationship.
pub(super) fn register_child(
    registry: &ChildControlRegistry,
    parent: SessionId,
    session: Session,
    runner: SessionRunner,
    prompt: String,
    parent_cancellation: Option<CancellationToken>,
) -> Result<ChildControlHandle, String> {
    registry.spawn(parent, session.id, runner, prompt, parent_cancellation)
}

#[allow(clippy::too_many_arguments)] // Mirrors SubagentTool's spawn inputs without changing its public contract.
pub(super) async fn run_foreground_registered(
    registry: &ChildControlRegistry,
    parent: SessionId,
    session: Session,
    runner: SessionRunner,
    prompt: String,
    cancel: CancellationToken,
    call_id: &str,
    profile_name: &str,
    event_bus: EventBus,
    sink: Option<Arc<dyn BackgroundSubagentResultSink>>,
) -> Result<ToolResult, ToolError> {
    let child_id = session.id;
    let handle = register_child(registry, parent, session, runner, prompt, Some(cancel))
        .map_err(ToolError::ExecutionFailed)?;
    let _monitor = monitor_child(
        handle.clone(),
        sink.clone(),
        event_bus.clone(),
        parent,
        profile_name.to_string(),
        false,
        false,
    );
    let generation = wait_for_started_run(&handle).await;
    let snapshot = wait_for_final_run(&handle, generation)
        .await
        .map_err(ToolError::ExecutionFailed)?;
    let messages = handle
        .latest_messages(crate::child_control::MAX_CHILD_INSPECTION_MESSAGES)
        .map_err(ToolError::ExecutionFailed)?;
    if let Some(sink) = &sink {
        let _ = sink.store_child_transcript(child_id, &messages);
        let (status, outcome) = child_terminal_status(
            snapshot.state == ChildRunState::Completed,
            snapshot.state == ChildRunState::Stopped,
        );
        let _ = sink.complete_child_session_with_outcome(child_id, status, outcome);
    }
    let (success, result) = match snapshot.outcome {
        Some(ChildRunOutcome::Completed { .. }) => (true, completion_text(&handle)),
        Some(ChildRunOutcome::QuestionAsked) => (
            false,
            Err("subagent requested an interactive question".to_string()),
        ),
        Some(ChildRunOutcome::Cancelled) => (false, Err("subagent was cancelled".to_string())),
        Some(ChildRunOutcome::Failed { error }) => (false, Err(error)),
        None => (
            false,
            Err("subagent stopped without a final result".to_string()),
        ),
    };
    let _ = event_bus.publish(SystemEvent::SubagentCompleted {
        parent_session_id: parent,
        child_session_id: child_id,
        success,
        summary: None,
    });
    result
        .map(|output| ToolResult {
            call_id: call_id.to_string(),
            output,
            is_error: false,
            images: Vec::new(),
        })
        .map_err(ToolError::ExecutionFailed)
}

#[allow(clippy::too_many_arguments)] // Mirrors SubagentTool's spawn inputs without changing its public contract.
pub(super) fn spawn_background_registered(
    registry: &ChildControlRegistry,
    session: Session,
    runner: SessionRunner,
    prompt: String,
    call_id: &str,
    display_name: String,
    agent_name: String,
    model_id: Option<String>,
    event_bus: EventBus,
    sink: Option<Arc<dyn BackgroundSubagentResultSink>>,
) -> Result<ToolResult, ToolError> {
    let child_id = session.id;
    let parent = session
        .parent_session_id
        .expect("child session has a parent session id");
    if let Some(sink) = &sink
        && let Err(error) =
            sink.store_child_session_with_prompt(&session, model_id.as_deref(), &prompt)
    {
        tracing::warn!(%child_id, %error, "failed to persist supervised child metadata");
        let _ = event_bus.publish(SystemEvent::ErrorOccurred {
            session_id: Some(parent),
            message: "A background subagent started, but its session details could not be saved."
                .to_string(),
        });
    }
    let handle = register_child(registry, parent, session, runner, prompt, None)
        .map_err(ToolError::ExecutionFailed)?;
    let _monitor = monitor_child(
        handle,
        sink,
        event_bus.clone(),
        parent,
        agent_name,
        true,
        true,
    );
    let _ = event_bus.publish(SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: child_id,
        call_id: Some(call_id.to_string()),
        agent: display_name,
        model_id,
    });
    Ok(ToolResult {
        call_id: call_id.to_string(),
        output: serde_json::json!({
            "status":"spawned",
            "child_session_id":child_id.to_string(),
            "mode":"background",
        })
        .to_string(),
        is_error: false,
        images: Vec::new(),
    })
}

/// Wait until the supervisor has entered its first run generation.
pub(super) async fn wait_for_started_run(handle: &ChildControlHandle) -> u64 {
    loop {
        let snapshot = handle.latest_run().await;
        if snapshot.run_generation > 0 {
            return snapshot.run_generation;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// Await the foreground child through any interrupt-triggered generations.
pub(super) async fn wait_for_final_run(
    handle: &ChildControlHandle,
    mut generation: u64,
) -> Result<crate::child_control::ChildRunSnapshot, String> {
    loop {
        let snapshot = handle.wait_for_run(generation).await?;
        if snapshot.state != ChildRunState::Restarting {
            return Ok(snapshot);
        }
        loop {
            let current = handle.latest_run().await;
            if current.run_generation > generation {
                generation = current.run_generation;
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
}

/// Persist each changed full transcript snapshot throughout the child's
/// lifetime. Stable message IDs make repeated writes idempotent, and the
/// internal snapshot intentionally remains unbounded by the inspection cap.
pub(super) fn monitor_child(
    handle: ChildControlHandle,
    sink: Option<Arc<dyn BackgroundSubagentResultSink>>,
    event_bus: EventBus,
    parent_session_id: SessionId,
    agent: String,
    report_completion: bool,
    publish_completion: bool,
) -> tokio::task::JoinHandle<()> {
    let mut run_starts = handle.subscribe_run_starts();
    tokio::spawn(async move {
        let mut persisted_generation = 0;
        let mut persisted_status: Option<(u64, SessionStatus)> = None;
        let mut announced_generation = 1;
        let mut pending_restart_generation = None;
        let mut persisted_messages = Vec::new();
        let mut transcript_persisted = sink.is_none();
        let mut reported_generation = 0;
        loop {
            let snapshot = handle.latest_run().await;
            if snapshot.state == ChildRunState::Retired {
                return;
            }
            while let Ok(generation) = run_starts.try_recv() {
                if generation > announced_generation {
                    pending_restart_generation = Some(generation);
                }
            }
            if let Some(generation) = pending_restart_generation {
                let saved = match &sink {
                    Some(sink) => sink
                        .complete_child_session(handle.child_session_id(), SessionStatus::Running)
                        .is_ok(),
                    None => true,
                };
                if !saved {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                persisted_status = Some((generation, SessionStatus::Running));
                let _ = event_bus.publish(SystemEvent::SubagentSpawned {
                    parent_session_id,
                    child_session_id: handle.child_session_id(),
                    call_id: None,
                    agent: agent.clone(),
                    model_id: None,
                });
                announced_generation = generation;
                pending_restart_generation = None;
            }
            if let Some(sink) = &sink {
                match handle.transcript_snapshot() {
                    Ok(messages) if !transcript_persisted || messages != persisted_messages => {
                        match sink.store_child_transcript(handle.child_session_id(), &messages) {
                            Ok(()) => {
                                persisted_messages = messages;
                                transcript_persisted = true;
                            }
                            Err(error) => {
                                transcript_persisted = false;
                                tracing::warn!(
                                    child_session_id = %handle.child_session_id(),
                                    %error,
                                    "failed to persist supervised child transcript snapshot"
                                );
                            }
                        }
                    }
                    Ok(_) => transcript_persisted = true,
                    Err(error) => {
                        transcript_persisted = false;
                        tracing::warn!(
                            child_session_id = %handle.child_session_id(),
                            %error,
                            "failed to snapshot supervised child transcript"
                        );
                    }
                }
            }
            let status = match snapshot.state {
                ChildRunState::Running | ChildRunState::Restarting => Some(SessionStatus::Running),
                ChildRunState::Completed => Some(SessionStatus::Completed),
                // A user/parent cancel stops the child; it is not a fault.
                ChildRunState::Stopped => Some(SessionStatus::Idle),
                ChildRunState::Failed => Some(SessionStatus::Faulted),
                ChildRunState::Starting | ChildRunState::Retired => None,
            };
            let terminal = matches!(
                snapshot.state,
                ChildRunState::Completed | ChildRunState::Stopped | ChildRunState::Failed
            );
            let reportable_outcome = matches!(
                snapshot.outcome,
                Some(
                    ChildRunOutcome::Completed { .. }
                        | ChildRunOutcome::QuestionAsked
                        | ChildRunOutcome::Failed { .. }
                )
            );
            // For reportable terminal outcomes, the durable report write also
            // stores the child terminal status atomically. Keeping the child
            // `running` until that write succeeds prevents parent waiters from
            // observing a quiescent tree before its reaction is durable.
            let report_persists_terminal = terminal && report_completion && reportable_outcome;
            let report_success =
                matches!(snapshot.outcome, Some(ChildRunOutcome::Completed { .. }));
            let persisted_terminal_status = status.map(|status| {
                if report_persists_terminal && !report_success {
                    SessionStatus::Faulted
                } else {
                    status
                }
            });
            if let Some(status) = persisted_terminal_status
                && persisted_status != Some((snapshot.run_generation, status))
                && (!report_persists_terminal || reported_generation >= snapshot.run_generation)
            {
                let outcome = terminal.then_some(match status {
                    SessionStatus::Completed => "completed",
                    SessionStatus::Idle => "cancelled",
                    _ => "failed",
                });
                let saved = match &sink {
                    Some(sink) => sink
                        .complete_child_session_with_outcome(
                            handle.child_session_id(),
                            status,
                            outcome,
                        )
                        .is_ok(),
                    None => true,
                };
                if saved {
                    persisted_status = Some((snapshot.run_generation, status));
                    if terminal {
                        let _ = event_bus.publish(SystemEvent::SessionStatusChanged {
                            session_id: handle.child_session_id(),
                            status,
                        });
                    }
                    if snapshot.state == ChildRunState::Running
                        && snapshot.run_generation > announced_generation
                    {
                        let _ = event_bus.publish(SystemEvent::SubagentSpawned {
                            parent_session_id,
                            child_session_id: handle.child_session_id(),
                            call_id: None,
                            agent: agent.clone(),
                            model_id: None,
                        });
                        announced_generation = snapshot.run_generation;
                    }
                }
            }
            if terminal && snapshot.run_generation > persisted_generation {
                let success = matches!(snapshot.outcome, Some(ChildRunOutcome::Completed { .. }));
                if publish_completion || snapshot.run_generation > 1 {
                    let _ = event_bus.publish(SystemEvent::SubagentCompleted {
                        parent_session_id,
                        child_session_id: handle.child_session_id(),
                        success,
                        summary: None,
                    });
                }
                persisted_generation = snapshot.run_generation;
            }
            // Report persistence has its own retry cursor: marking the
            // completion event as published must not suppress retries after a
            // transient database failure.
            if terminal && report_completion && snapshot.run_generation > reported_generation {
                let success = matches!(snapshot.outcome, Some(ChildRunOutcome::Completed { .. }));
                let summary = match snapshot.outcome.as_ref() {
                    Some(ChildRunOutcome::Completed { summary }) => summary.clone(),
                    Some(ChildRunOutcome::QuestionAsked) => {
                        "The subagent requested interactive input, which is unavailable in this run."
                            .to_string()
                    }
                    Some(ChildRunOutcome::Cancelled) => "The subagent was cancelled.".to_string(),
                    Some(ChildRunOutcome::Failed { error }) => error.clone(),
                    None => "The subagent stopped without a final result.".to_string(),
                };
                if reportable_outcome {
                    match &sink {
                        Some(sink) => match sink.store(BackgroundSubagentResult {
                            parent_session_id,
                            child_session_id: handle.child_session_id(),
                            agent: agent.clone(),
                            success,
                            summary,
                        }) {
                            Ok(()) => {
                                reported_generation = snapshot.run_generation;
                            }
                            Err(error) => tracing::warn!(
                                child_session_id = %handle.child_session_id(),
                                %error,
                                "failed to persist background child completion report"
                            ),
                        },
                        None => reported_generation = snapshot.run_generation,
                    }
                } else {
                    reported_generation = snapshot.run_generation;
                }
            }
            // Keep the lightweight registry handle and its transcript for
            // parent-authorized inspection, but release both this monitor's
            // transcript copy and its polling task after completion is durable.
            if snapshot.state == ChildRunState::Completed
                && transcript_persisted
                && persisted_status == Some((snapshot.run_generation, SessionStatus::Completed))
                && (!report_completion || reported_generation >= snapshot.run_generation)
            {
                drop(persisted_messages);
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

/// Map the control-plane state to the old synchronous `TurnResult` contract.
pub(super) fn completion_text(handle: &ChildControlHandle) -> Result<String, String> {
    let messages = handle.latest_messages(crate::child_control::MAX_CHILD_INSPECTION_MESSAGES)?;
    messages
        .into_iter()
        .rev()
        .find(|message| message.role == mahcode_core::Role::Assistant)
        .map(|message| message.content)
        .ok_or_else(|| "child run completed without an assistant message".into())
}
