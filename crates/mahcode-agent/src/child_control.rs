//! In-process control plane for hierarchical child-agent sessions.
//!
//! Supervisors retain one runner per child. Controls serialize at turn
//! boundaries, and stopped children remain inspectable and resumable by ID.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use mahcode_core::{Message, SessionId};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::error::AgentError;
use crate::runner::{CancellationToken, PreparedSteerInput, SessionRunner, SteerInput, TurnResult};

#[path = "child_control/inspection.rs"]
mod inspection;
use inspection::bounded_message_projection;
pub use inspection::{ChildInspectionMessage, ChildInspectionTruncation};

/// Maximum messages a caller can request from a live child snapshot.
pub const MAX_CHILD_INSPECTION_MESSAGES: usize = 100;
const MAX_RETAINED_RUN_SNAPSHOTS: usize = 64;
const MAX_CHILD_COMPLETION_SUMMARY_CHARS: usize = 32 * 1024;
const CHILD_COMPLETION_SUMMARY_TRUNCATION_MARKER: &str = "\n\n[Completion summary truncated at 32,768 characters; inspect the child session for the full result.]";

/// Lifecycle state visible to authorized child supervisors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildRunState {
    Starting,
    Running,
    Restarting,
    Completed,
    Stopped,
    Failed,
    Retired,
}

/// Result published for a child run. Text is bounded before it leaves the
/// supervisor, while the full transcript remains available to inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildRunOutcome {
    Completed { summary: String },
    QuestionAsked,
    Cancelled,
    Failed { error: String },
}

/// Current or most recently completed run, identified independently from the
/// child session generation so resume consumers cannot mistake stale results
/// for the active run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildRunSnapshot {
    pub run_generation: u64,
    pub state: ChildRunState,
    pub outcome: Option<ChildRunOutcome>,
}

/// Accepted/rejected result for a control request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildControlResult {
    Accepted,
    Rejected,
}

impl ChildControlResult {
    pub fn accepted(self) -> bool {
        matches!(self, Self::Accepted)
    }
}

/// Runtime record and supervisor registry. Registry scope is hierarchical:
/// callers may inspect/control only direct children and descendants.
#[derive(Clone, Default)]
pub struct ChildControlRegistry {
    entries: Arc<RwLock<HashMap<SessionId, ChildControlHandle>>>,
    next_generation: Arc<AtomicU64>,
}

impl ChildControlRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start supervising a child runner. The returned handle is the stable
    /// session-ID based control surface; the first run begins immediately.
    pub fn spawn(
        &self,
        parent_session_id: SessionId,
        child_session_id: SessionId,
        runner: SessionRunner,
        initial_prompt: String,
        parent_cancellation: Option<CancellationToken>,
    ) -> Result<ChildControlHandle, String> {
        if runner.session().id != child_session_id
            || runner.session().parent_session_id != Some(parent_session_id)
        {
            return Err("runner identity does not match the registered child relationship".into());
        }
        let (command_tx, command_rx) = mpsc::unbounded_channel();
        let (outcome_tx, outcome_rx) = watch::channel(ChildRunSnapshot {
            run_generation: 0,
            state: ChildRunState::Starting,
            outcome: None,
        });
        let (run_started_tx, _) = broadcast::channel(32);
        let run_history = Arc::new(RwLock::new(VecDeque::from([outcome_rx.borrow().clone()])));
        let transcript = Arc::new(RwLock::new(Vec::new()));
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let handle = ChildControlHandle {
            child_session_id,
            parent_session_id,
            generation,
            command_tx,
            steer_tx: Arc::new(RwLock::new(None)),
            transcript: Arc::clone(&transcript),
            run_history: Arc::clone(&run_history),
            outcome_tx: outcome_tx.clone(),
            outcome_rx,
            run_started_tx: run_started_tx.clone(),
            lifecycle: Arc::new(tokio::sync::Mutex::new(())),
            retired: Arc::new(AtomicBool::new(false)),
        };

        {
            let mut entries = self
                .entries
                .write()
                .map_err(|_| "child registry lock poisoned".to_string())?;
            if entries.contains_key(&child_session_id) {
                return Err(format!(
                    "child session {child_session_id} is already supervised"
                ));
            }
            entries.insert(child_session_id, handle.clone());
        }

        tokio::spawn(supervise_child(
            runner.with_transcript_observer(transcript),
            initial_prompt,
            parent_cancellation,
            command_rx,
            Arc::clone(&handle.steer_tx),
            run_history,
            outcome_tx,
            run_started_tx,
        ));
        Ok(handle)
    }

    /// Remove a terminal child only if `handle` still identifies the current
    /// registration generation. A late completion callback from an older run
    /// therefore cannot erase a newer same-ID resume.
    pub async fn remove_if_current(&self, handle: &ChildControlHandle) -> Result<bool, String> {
        let _lifecycle = handle.lifecycle.lock().await;
        if handle.retired.load(Ordering::Acquire) {
            return Ok(false);
        }
        if matches!(
            handle.state(),
            ChildRunState::Starting | ChildRunState::Running | ChildRunState::Restarting
        ) {
            return Ok(false);
        }
        let removed = {
            let mut entries = self
                .entries
                .write()
                .map_err(|_| "child registry lock poisoned".to_string())?;
            if entries
                .get(&handle.child_session_id)
                .is_some_and(|current| current.generation == handle.generation)
            {
                entries.remove(&handle.child_session_id);
                true
            } else {
                false
            }
        };
        if !removed {
            return Ok(false);
        }
        handle.retired.store(true, Ordering::Release);
        let mut snapshot = handle.outcome_rx.borrow().clone();
        snapshot.state = ChildRunState::Retired;
        publish_snapshot(&handle.outcome_tx, &handle.run_history, snapshot);
        let (reply_tx, reply_rx) = oneshot::channel();
        if handle
            .command_tx
            .send(ChildCommand::Retire { reply: reply_tx })
            .is_ok()
        {
            let _ = reply_rx.await;
        }
        Ok(true)
    }

    /// Get a child handle only when it belongs to `caller_session_id`'s
    /// descendant tree.
    pub fn get_authorized(
        &self,
        caller_session_id: SessionId,
        child_session_id: SessionId,
    ) -> Result<ChildControlHandle, String> {
        let entries = self
            .entries
            .read()
            .map_err(|_| "child registry lock poisoned".to_string())?;
        let Some(handle) = entries.get(&child_session_id) else {
            return Err(format!("child session {child_session_id} is not available"));
        };
        if !is_descendant(caller_session_id, child_session_id, &entries) {
            return Err("child session is outside the caller's authorized tree".to_string());
        }
        Ok(handle.clone())
    }

    /// Return direct children and descendants of `caller_session_id`.
    pub fn list_authorized(
        &self,
        caller_session_id: SessionId,
    ) -> Result<Vec<ChildControlHandle>, String> {
        let entries = self
            .entries
            .read()
            .map_err(|_| "child registry lock poisoned".to_string())?;
        let mut children: Vec<_> = entries
            .values()
            .filter(|handle| is_descendant(caller_session_id, handle.child_session_id, &entries))
            .cloned()
            .collect();
        children.sort_by_key(|handle| handle.child_session_id.to_string());
        Ok(children)
    }
}

fn is_descendant(
    ancestor: SessionId,
    candidate: SessionId,
    entries: &HashMap<SessionId, ChildControlHandle>,
) -> bool {
    let mut current = candidate;
    let mut remaining = entries.len();
    while remaining > 0 {
        let Some(handle) = entries.get(&current) else {
            return false;
        };
        if handle.parent_session_id == ancestor {
            return true;
        }
        current = handle.parent_session_id;
        remaining -= 1;
    }
    false
}

/// A cloneable handle for a supervised child session.
#[derive(Clone)]
pub struct ChildControlHandle {
    child_session_id: SessionId,
    parent_session_id: SessionId,
    generation: u64,
    command_tx: mpsc::UnboundedSender<ChildCommand>,
    steer_tx: Arc<RwLock<Option<mpsc::UnboundedSender<SteerInput>>>>,
    transcript: Arc<RwLock<Vec<Message>>>,
    run_history: Arc<RwLock<VecDeque<ChildRunSnapshot>>>,
    outcome_tx: watch::Sender<ChildRunSnapshot>,
    outcome_rx: watch::Receiver<ChildRunSnapshot>,
    run_started_tx: broadcast::Sender<u64>,
    lifecycle: Arc<tokio::sync::Mutex<()>>,
    retired: Arc<AtomicBool>,
}

impl ChildControlHandle {
    pub fn child_session_id(&self) -> SessionId {
        self.child_session_id
    }

    pub fn parent_session_id(&self) -> SessionId {
        self.parent_session_id
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn state(&self) -> ChildRunState {
        self.outcome_rx.borrow().state
    }

    pub async fn latest_run(&self) -> ChildRunSnapshot {
        self.outcome_rx.borrow().clone()
    }

    /// Subscribe to one signal for every supervisor generation start.
    pub fn subscribe_run_starts(&self) -> broadcast::Receiver<u64> {
        self.run_started_tx.subscribe()
    }

    /// Wait for a specific run generation to reach a terminal state. Dropping
    /// this future only drops its watch receiver; it never changes the child.
    pub async fn wait_for_run(&self, generation: u64) -> Result<ChildRunSnapshot, String> {
        let mut updates = self.outcome_rx.clone();
        loop {
            // Advance the watch cursor first. A run can finish and a newer run
            // can start while history is inspected; doing this before the
            // authoritative history read prevents consuming that notification
            // and then waiting forever for another one.
            let snapshot = updates.borrow_and_update().clone();
            if let Ok(history) = self.run_history.read()
                && let Some(snapshot) = history
                    .iter()
                    .find(|snapshot| snapshot.run_generation == generation)
                    .filter(|snapshot| is_terminal(snapshot.state) || snapshot.outcome.is_some())
            {
                return Ok(snapshot.clone());
            }
            if snapshot.run_generation > generation
                && self.run_history.read().ok().is_none_or(|history| {
                    !history.iter().any(|run| run.run_generation == generation)
                })
            {
                return Err(format!(
                    "child run generation {generation} is no longer current"
                ));
            }
            if snapshot.run_generation == generation
                && (is_terminal(snapshot.state) || snapshot.outcome.is_some())
            {
                return Ok(snapshot);
            }
            updates
                .changed()
                .await
                .map_err(|_| "child supervisor stopped before the run completed".to_string())?;
        }
    }

    pub fn latest_messages(&self, limit: usize) -> Result<Vec<Message>, String> {
        if limit == 0 || limit > MAX_CHILD_INSPECTION_MESSAGES {
            return Err(format!(
                "limit must be between 1 and {MAX_CHILD_INSPECTION_MESSAGES}"
            ));
        }
        let transcript = self
            .transcript
            .read()
            .map_err(|_| "child transcript lock poisoned".to_string())?;
        let start = transcript.len().saturating_sub(limit);
        Ok(transcript[start..].to_vec())
    }

    pub fn latest_messages_bounded(
        &self,
        limit: usize,
        max_bytes: usize,
    ) -> Result<Vec<ChildInspectionMessage>, String> {
        if limit == 0 || limit > MAX_CHILD_INSPECTION_MESSAGES {
            return Err(format!(
                "limit must be between 1 and {MAX_CHILD_INSPECTION_MESSAGES}"
            ));
        }
        if max_bytes < 256 {
            return Err("inspection byte limit must be at least 256".to_string());
        }
        let transcript = self
            .transcript
            .read()
            .map_err(|_| "child transcript lock poisoned".to_string())?;
        let start = transcript.len().saturating_sub(limit);
        let selected = &transcript[start..];
        if selected.is_empty() {
            return Ok(Vec::new());
        }

        let per_message_budget = max_bytes
            .saturating_sub(selected.len() + 2)
            .checked_div(selected.len())
            .unwrap_or_default();
        selected
            .iter()
            .map(|message| bounded_message_projection(message, per_message_budget))
            .collect()
    }

    /// Snapshot the full live transcript for trusted persistence plumbing.
    /// User-facing inspection tools should use the bounded latest-N method.
    pub fn transcript_snapshot(&self) -> Result<Vec<Message>, String> {
        self.transcript
            .read()
            .map(|transcript| transcript.clone())
            .map_err(|_| "child transcript lock poisoned".to_string())
    }

    /// Forward a server-prepared steer request through the runner's current
    /// safe-boundary channel and return its persisted/applied acknowledgement.
    pub async fn steer(&self, input: SteerInput) -> ChildControlResult {
        let _lifecycle = self.lifecycle.lock().await;
        if self.retired.load(Ordering::Acquire) {
            let _ = input.acknowledgment.send(false);
            return ChildControlResult::Rejected;
        }
        if self.state() != ChildRunState::Running {
            let _ = input.acknowledgment.send(false);
            return ChildControlResult::Rejected;
        }
        let sender = self.steer_tx.read().ok().and_then(|sender| sender.clone());
        let Some(sender) = sender else {
            let _ = input.acknowledgment.send(false);
            return ChildControlResult::Rejected;
        };
        if sender.send(input).is_err() {
            return ChildControlResult::Rejected;
        }
        ChildControlResult::Accepted
    }

    /// Interrupt the active turn, close any unfinished tool calls, and start
    /// a new turn on this same runner/session with `message`.
    pub async fn interrupt_and_inject(&self, message: String) -> ChildControlResult {
        self.request(|reply| ChildCommand::Interrupt { message, reply })
            .await
    }

    /// Interrupt after durably persisting a stable-ID injected message. The
    /// input acknowledgement resolves after the next runner records it.
    pub async fn interrupt_and_inject_input(&self, input: SteerInput) -> ChildControlResult {
        self.request(|reply| ChildCommand::InterruptInput { input, reply })
            .await
    }

    /// Stop this child without restarting it. Its transcript and ID remain
    /// available for inspection and later resume.
    pub async fn cancel(&self) -> ChildControlResult {
        self.request(|reply| ChildCommand::Cancel { reply }).await
    }

    /// Resume a stopped or failed child using the same runner and session ID.
    pub async fn resume(&self, message: String) -> ChildControlResult {
        self.request(|reply| ChildCommand::Resume { message, reply })
            .await
    }

    /// Resume after durable persistence of a stable-ID message.
    pub async fn resume_input(&self, input: SteerInput) -> ChildControlResult {
        self.request(|reply| ChildCommand::ResumeInput { input, reply })
            .await
    }

    pub async fn latest_outcome(&self) -> Option<ChildRunOutcome> {
        self.latest_run().await.outcome
    }

    async fn request(
        &self,
        command: impl FnOnce(oneshot::Sender<ChildControlResult>) -> ChildCommand,
    ) -> ChildControlResult {
        let _lifecycle = self.lifecycle.lock().await;
        if self.retired.load(Ordering::Acquire) {
            return ChildControlResult::Rejected;
        }
        let (reply_tx, reply_rx) = oneshot::channel();
        if let Err(error) = self.command_tx.send(command(reply_tx)) {
            error.0.reject();
            return ChildControlResult::Rejected;
        }
        reply_rx.await.unwrap_or(ChildControlResult::Rejected)
    }
}

enum ChildCommand {
    Interrupt {
        message: String,
        reply: oneshot::Sender<ChildControlResult>,
    },
    InterruptInput {
        input: SteerInput,
        reply: oneshot::Sender<ChildControlResult>,
    },
    Cancel {
        reply: oneshot::Sender<ChildControlResult>,
    },
    Resume {
        message: String,
        reply: oneshot::Sender<ChildControlResult>,
    },
    ResumeInput {
        input: SteerInput,
        reply: oneshot::Sender<ChildControlResult>,
    },
    Retire {
        reply: oneshot::Sender<()>,
    },
}

impl ChildCommand {
    fn reject(self) {
        if let Self::InterruptInput { input, .. } | Self::ResumeInput { input, .. } = self {
            let _ = input.acknowledgment.send(false);
        }
    }
}

#[derive(Clone, Copy)]
enum StopReason {
    Interrupt,
    Cancel,
    Parent,
}

enum QueuedInput {
    Legacy(String),
    Prepared(Box<PreparedSteerInput>),
}

#[allow(clippy::too_many_arguments)]
async fn supervise_child(
    mut runner: SessionRunner,
    initial_prompt: String,
    parent_cancellation: Option<CancellationToken>,
    mut commands: mpsc::UnboundedReceiver<ChildCommand>,
    steer_slot: Arc<RwLock<Option<mpsc::UnboundedSender<SteerInput>>>>,
    run_history: Arc<RwLock<VecDeque<ChildRunSnapshot>>>,
    outcome_tx: watch::Sender<ChildRunSnapshot>,
    run_started_tx: broadcast::Sender<u64>,
) {
    let mut next_input = Some(QueuedInput::Legacy(initial_prompt));
    let mut parent_was_cancelled = false;
    let mut run_generation = 0_u64;
    let mut start_reply: Option<oneshot::Sender<ChildControlResult>> = None;

    loop {
        let Some(input) = next_input.take() else {
            loop {
                match commands.recv().await {
                    Some(ChildCommand::Resume { message, reply })
                        if matches!(
                            outcome_tx.borrow().state,
                            ChildRunState::Stopped | ChildRunState::Failed
                        ) =>
                    {
                        next_input = Some(QueuedInput::Legacy(message));
                        start_reply = Some(reply);
                        break;
                    }
                    Some(ChildCommand::ResumeInput { input, reply })
                        if matches!(
                            outcome_tx.borrow().state,
                            ChildRunState::Stopped | ChildRunState::Failed
                        ) =>
                    {
                        match persist_control_input(runner.session().id, input).await {
                            Ok(prepared) => {
                                next_input = Some(QueuedInput::Prepared(Box::new(prepared)));
                                start_reply = Some(reply);
                                break;
                            }
                            Err(()) => {
                                let _ = reply.send(ChildControlResult::Rejected);
                            }
                        }
                    }
                    Some(ChildCommand::Retire { reply }) => {
                        let _ = reply.send(());
                        return;
                    }
                    Some(ChildCommand::Cancel { reply }) => {
                        let _ = reply.send(ChildControlResult::Accepted);
                    }
                    Some(ChildCommand::Interrupt { reply, .. }) => {
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    Some(ChildCommand::InterruptInput { input, reply }) => {
                        let _ = input.acknowledgment.send(false);
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    Some(ChildCommand::Resume { reply, .. }) => {
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    Some(ChildCommand::ResumeInput { input, reply }) => {
                        let _ = input.acknowledgment.send(false);
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    None => return,
                }
            }
            continue;
        };

        let cancellation = CancellationToken::new();
        run_generation = run_generation.saturating_add(1);
        publish_snapshot(
            &outcome_tx,
            &run_history,
            ChildRunSnapshot {
                run_generation,
                state: ChildRunState::Running,
                outcome: None,
            },
        );
        let _ = run_started_tx.send(run_generation);
        if let Some(reply) = start_reply.take() {
            let _ = reply.send(ChildControlResult::Accepted);
        }
        let (steer_tx, steer_rx) = mpsc::unbounded_channel();
        if let Ok(mut slot) = steer_slot.write() {
            *slot = Some(steer_tx.clone());
        }
        let (initial_inputs, prepared_input) = match input {
            QueuedInput::Legacy(message) => (vec![message], None),
            QueuedInput::Prepared(input) => (Vec::new(), Some(input)),
        };
        let child_session_id = runner.session().id;
        let mut turn = Box::pin(async {
            match prepared_input {
                Some(input) => {
                    runner
                        .run_turn_with_prepared_input(
                            initial_inputs,
                            *input,
                            cancellation.clone(),
                            steer_rx,
                        )
                        .await
                }
                None => {
                    runner
                        .run_turn_with_inputs(initial_inputs, cancellation.clone(), steer_rx)
                        .await
                }
            }
        });
        let mut stop_reason: Option<StopReason> = None;
        let mut stop_reply: Option<oneshot::Sender<ChildControlResult>> = None;
        let result = loop {
            tokio::select! {
                result = &mut turn => break result,
                command = commands.recv() => match command {
                    Some(ChildCommand::Interrupt { message, reply }) => {
                        if stop_reason.is_some() {
                            let _ = reply.send(ChildControlResult::Rejected);
                        } else {
                            stop_reason = Some(StopReason::Interrupt);
                            stop_reply = Some(reply);
                            next_input = Some(QueuedInput::Legacy(message));
                            cancellation.cancel();
                        }
                    }
                    Some(ChildCommand::InterruptInput { input, reply }) => {
                        if stop_reason.is_some() {
                            let _ = input.acknowledgment.send(false);
                            let _ = reply.send(ChildControlResult::Rejected);
                        } else {
                            match persist_control_input(child_session_id, input).await {
                                Ok(prepared) => {
                                    stop_reason = Some(StopReason::Interrupt);
                                    stop_reply = Some(reply);
                                    next_input = Some(QueuedInput::Prepared(Box::new(prepared)));
                                    cancellation.cancel();
                                }
                                Err(()) => {
                                    let _ = reply.send(ChildControlResult::Rejected);
                                }
                            }
                        }
                    }
                    Some(ChildCommand::Cancel { reply }) => {
                        if stop_reason.is_some() {
                            let _ = reply.send(ChildControlResult::Rejected);
                        } else {
                            stop_reason = Some(StopReason::Cancel);
                            stop_reply = Some(reply);
                            cancellation.cancel();
                        }
                    }
                    Some(ChildCommand::Resume { reply, .. }) => {
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    Some(ChildCommand::ResumeInput { input, reply }) => {
                        let _ = input.acknowledgment.send(false);
                        let _ = reply.send(ChildControlResult::Rejected);
                    }
                    Some(ChildCommand::Retire { reply }) => {
                        let _ = reply.send(());
                        cancellation.cancel();
                        stop_reason = Some(StopReason::Parent);
                    }
                    None => {
                        cancellation.cancel();
                        stop_reason = Some(StopReason::Cancel);
                    }
                },
                _ = wait_for_parent_cancellation(parent_cancellation.as_ref()), if !parent_was_cancelled => {
                    parent_was_cancelled = true;
                    stop_reason = Some(StopReason::Parent);
                    cancellation.cancel();
                }
            }
        };
        drop(turn);

        let restart_after_interrupt = if matches!(next_input, Some(QueuedInput::Prepared(_)))
            && matches!(stop_reason, Some(StopReason::Interrupt))
        {
            true
        } else {
            preserve_interrupt_input(&mut next_input, stop_reason, &result)
        };

        if let Ok(mut slot) = steer_slot.write() {
            *slot = None;
        }

        let (outcome, stop_result) = match result {
            Ok(TurnResult::Completed { final_message, .. }) => (
                ChildRunOutcome::Completed {
                    summary: bounded_completion_summary(&final_message.content),
                },
                ChildControlResult::Rejected,
            ),
            Ok(TurnResult::QuestionAsked { .. }) => {
                (ChildRunOutcome::QuestionAsked, ChildControlResult::Rejected)
            }
            Err(AgentError::Cancelled) => {
                runner.close_interrupted_tool_calls("the child turn was interrupted");
                match stop_reason.unwrap_or(StopReason::Cancel) {
                    StopReason::Interrupt => {
                        // The injected instruction starts the next iteration
                        // on the same runner and session ID.
                        if next_input.is_none() {
                            (
                                ChildRunOutcome::Failed {
                                    error: "interrupt lost its continuation".into(),
                                },
                                ChildControlResult::Accepted,
                            )
                        } else {
                            (ChildRunOutcome::Cancelled, ChildControlResult::Accepted)
                        }
                    }
                    StopReason::Cancel => {
                        next_input = None;
                        (ChildRunOutcome::Cancelled, ChildControlResult::Accepted)
                    }
                    StopReason::Parent => {
                        next_input = None;
                        (ChildRunOutcome::Cancelled, ChildControlResult::Accepted)
                    }
                }
            }
            Err(error) => {
                next_input = None;
                (
                    ChildRunOutcome::Failed {
                        error: error.to_string().chars().take(2_000).collect(),
                    },
                    ChildControlResult::Rejected,
                )
            }
        };
        let terminal_state = match &outcome {
            ChildRunOutcome::Completed { .. } | ChildRunOutcome::QuestionAsked => {
                ChildRunState::Completed
            }
            ChildRunOutcome::Cancelled if restart_after_interrupt && next_input.is_some() => {
                ChildRunState::Restarting
            }
            ChildRunOutcome::Cancelled => ChildRunState::Stopped,
            ChildRunOutcome::Failed { .. } => ChildRunState::Failed,
        };
        publish_snapshot(
            &outcome_tx,
            &run_history,
            ChildRunSnapshot {
                run_generation,
                state: terminal_state,
                outcome: Some(outcome),
            },
        );
        if let Some(reply) = stop_reply.take() {
            let _ = reply.send(stop_result);
        }

        // Completed sessions remain inspectable through the registry handle,
        // but cannot be resumed. Drop the heavy runner and its context now;
        // stopped and failed sessions retain the runner for same-ID resume.
        if terminal_state == ChildRunState::Completed {
            return;
        }

        if next_input.is_some() {
            continue;
        }

        if commands.is_closed() {
            return;
        }
    }
}

async fn wait_for_parent_cancellation(token: Option<&CancellationToken>) {
    match token {
        Some(token) => token.cancelled().await,
        None => std::future::pending::<()>().await,
    }
}

fn bounded_completion_summary(summary: &str) -> String {
    let text_limit = MAX_CHILD_COMPLETION_SUMMARY_CHARS
        .saturating_sub(CHILD_COMPLETION_SUMMARY_TRUNCATION_MARKER.chars().count());
    let mut chars = summary.chars();
    let prefix: String = chars.by_ref().take(text_limit).collect();
    if chars.next().is_some() {
        format!("{prefix}{CHILD_COMPLETION_SUMMARY_TRUNCATION_MARKER}")
    } else {
        prefix
    }
}

async fn persist_control_input(
    child_session_id: SessionId,
    input: SteerInput,
) -> Result<PreparedSteerInput, ()> {
    let SteerInput {
        id,
        content,
        skill_context,
        persistence_request,
        acknowledgment,
        interrupt: _,
    } = input;
    let (persisted_tx, persisted_rx) = oneshot::channel();
    if persistence_request.send(persisted_tx).is_err() || !matches!(persisted_rx.await, Ok(true)) {
        let _ = acknowledgment.send(false);
        return Err(());
    }
    let mut message = Message::user(child_session_id, content);
    message.id = id;
    Ok(PreparedSteerInput {
        message,
        skill_context,
        acknowledgment,
    })
}

fn is_terminal(state: ChildRunState) -> bool {
    matches!(
        state,
        ChildRunState::Completed
            | ChildRunState::Stopped
            | ChildRunState::Failed
            | ChildRunState::Retired
    )
}

fn preserve_interrupt_input(
    next_input: &mut Option<QueuedInput>,
    stop_reason: Option<StopReason>,
    result: &Result<TurnResult, AgentError>,
) -> bool {
    let restart = matches!(stop_reason, Some(StopReason::Interrupt))
        && matches!(result, Err(AgentError::Cancelled));
    if matches!(stop_reason, Some(StopReason::Interrupt)) && !restart {
        // The turn completed (including QuestionAsked) before cancellation
        // took effect, so do not run the rejected injected message separately.
        if matches!(next_input, Some(QueuedInput::Legacy(_))) {
            *next_input = None;
        }
    }
    restart
}

fn publish_snapshot(
    outcome_tx: &watch::Sender<ChildRunSnapshot>,
    run_history: &RwLock<VecDeque<ChildRunSnapshot>>,
    snapshot: ChildRunSnapshot,
) {
    if let Ok(mut history) = run_history.write() {
        if let Some(current) = history
            .iter_mut()
            .find(|current| current.run_generation == snapshot.run_generation)
        {
            *current = snapshot.clone();
        } else {
            history.push_back(snapshot.clone());
            while history.len() > MAX_RETAINED_RUN_SNAPSHOTS {
                history.pop_front();
            }
        }
    }
    outcome_tx.send_replace(snapshot);
}

#[cfg(test)]
#[path = "child_control_tests.rs"]
mod tests;
