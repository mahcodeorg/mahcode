//! Step loop driving a multi-turn agent session.
//!
//! [`SessionRunner`] is the engine behind every `mahcode` session turn: it
//! assembles a [`CompletionRequest`](mahcode_provider::CompletionRequest)
//! from the session via the [`ContextAssembler`], streams the provider's
//! response through a [`StreamAccumulator`](mahcode_provider::StreamAccumulator),
//! publishes real-time [`SystemEvent`](mahcode_core::SystemEvent)s to the
//! [`EventBus`](mahcode_core::EventBus), executes requested tool calls
//! through the [`ToolRegistry`](mahcode_core::tool::ToolRegistry) either
//! sequentially or concurrently, appends every message back to the session,
//! and stops when the turn completes, the model asks an interactive
//! question, or the caller cancels.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use futures_util::{StreamExt, future::join_all};
use tokio::sync::mpsc;
use tracing::trace;

use crate::compaction_config::CompactionSettings;
use crate::context::ContextAssembler;
use crate::error::AgentError;
use mahcode_core::{
    EventBus, Message, MessageId, ProcessHost, Session, SystemEvent, TokenUsage, ToolCall,
    ToolDefinition, ToolResult,
    tool::{ToolContext, ToolError, ToolPermissionService, ToolRegistry},
};
use mahcode_provider::{
    CompletionRequest, LlmProvider, ProviderError, StreamAccumulator, StreamChunk, ToolCallDelta,
};

#[path = "runner_compaction.rs"]
mod compaction;
#[path = "runner_token.rs"]
mod token;
pub use token::CancellationToken;

/// Maximum time to wait for the provider to open a stream or send its next
/// event. A stalled stream becomes a retryable provider error instead of
/// leaving the session in `thinking` forever.
pub(crate) const PROVIDER_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// Callback invoked when a message is committed to a runner's transcript.
pub type MessageObserver = Arc<dyn Fn(&Message) + Send + Sync>;

/// Persists a compacted checkpoint transactionally before it becomes active history.
pub type CheckpointPersister = Arc<dyn Fn(&[Message]) -> Result<(), String> + Send + Sync>;
/// Resolves a project-configured compaction model to its provider.
pub type CompactionProviderResolver =
    Arc<dyn Fn(&str) -> Option<Arc<dyn LlmProvider>> + Send + Sync>;

// ---------------------------------------------------------------------------
// RunnerConfig
// ---------------------------------------------------------------------------

/// Configuration for a [`SessionRunner`].
#[derive(Clone, Debug)]
pub struct RunnerConfig {
    /// When `true` and more than one tool call is requested in a step,
    /// execute them concurrently via [`futures_util::future::join_all`].
    pub parallel_tool_execution: bool,
    /// Number of transient provider stream failures to retry after the first
    /// attempt. Retries wait 3, 4, ... seconds, up to 12 seconds each.
    pub max_provider_retries: usize,
    /// Maximum number of model/tool steps allowed in a single turn before stopping.
    pub max_steps: usize,
    pub permission_mode: mahcode_core::PermissionMode,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            parallel_tool_execution: true,
            max_provider_retries: 10,
            max_steps: usize::MAX,
            permission_mode: mahcode_core::PermissionMode::FullAccess,
        }
    }
}

// ---------------------------------------------------------------------------
// TurnResult
// ---------------------------------------------------------------------------

/// Terminal outcome of a single [`SessionRunner::run_turn`] invocation.
#[derive(Clone, Debug)]
pub enum TurnResult {
    /// The assistant produced a final message with no further tool calls.
    Completed {
        /// The final assistant message.
        final_message: Message,
        /// Number of steps taken.
        steps: usize,
        /// Aggregated token usage across every step of the turn.
        total_usage: TokenUsage,
    },
    /// The assistant invoked the interactive `question` tool and is waiting
    /// for the user's answer.
    QuestionAsked {
        /// The `question` tool call the assistant requested.
        question_tool_call: ToolCall,
        /// Assistant message containing the tool call.
        message_id: MessageId,
        /// Number of steps taken.
        steps: usize,
    },
}

/// A stable, client-originated instruction delivered to a running turn.
#[derive(Debug)]
pub struct SteerInput {
    /// Identifier used for acknowledgement and reconnect retries.
    pub id: MessageId,
    /// User text to add at the next safe model/tool boundary.
    pub content: String,
    /// Server-resolved skill instructions for recognized mentions in content.
    pub skill_context: String,
    /// The runner requests durable persistence at the safe boundary and waits
    /// for the server to return this result before recording the steer.
    pub persistence_request: tokio::sync::oneshot::Sender<tokio::sync::oneshot::Sender<bool>>,
    /// Resolved only after the runner records the input at a safe boundary.
    pub acknowledgment: tokio::sync::oneshot::Sender<bool>,
    /// Stop the current step so the message is answered right away instead
    /// of at the next tool boundary. Honored by external engines that can
    /// interrupt without exiting (Claude Code); the native runner ignores it.
    pub interrupt: bool,
}

/// A child control message whose durable persistence has already succeeded.
/// The runner acknowledges only after recording it in the session context.
#[derive(Debug)]
pub struct PreparedSteerInput {
    pub message: Message,
    pub skill_context: String,
    pub acknowledgment: tokio::sync::oneshot::Sender<bool>,
}

// ---------------------------------------------------------------------------
// SessionRunner
// ---------------------------------------------------------------------------

/// Drives the multi-turn agent loop for one [`Session`].
///
/// The runner owns the session's message transcript (mirrored into the
/// [`ContextAssembler`] so each step is assembled from the full history),
/// the LLM provider, the tool registry, and the event bus.
pub struct SessionRunner {
    /// Session metadata (id, project, agent, status…).
    session: Session,
    /// LLM provider backend.
    provider: Arc<dyn LlmProvider>,
    /// Tool registry dispatching [`ToolCall`](mahcode_core::ToolCall)s.
    tools: ToolRegistry,
    /// Broadcast bus for real-time stream and lifecycle events.
    event_bus: EventBus,
    /// Assembles provider requests from session history + tool definitions.
    context_assembler: ContextAssembler,
    /// Runner behavior knobs.
    config: RunnerConfig,
    /// Host-side approval service for out-of-workspace filesystem access.
    permission_service: Option<Arc<dyn ToolPermissionService>>,
    /// Host registry for background processes started by tools.
    process_host: Option<Arc<dyn ProcessHost>>,
    /// Message transcript appended turn by turn.
    messages: Vec<Message>,
    /// Optional shared live transcript for supervisors inspecting this run.
    transcript_observer: Option<Arc<RwLock<Vec<Message>>>>,
    message_observer: Option<MessageObserver>,
    checkpoint_persister: Option<CheckpointPersister>,
    compaction_provider_resolver: Option<CompactionProviderResolver>,
    model_context_window_tokens: Option<usize>,
    compaction_settings: Option<CompactionSettings>,
    compaction_settings_error: Option<String>,
    compaction_diagnostic_reported: bool,
    compaction_attempted_for_context: bool,
}

impl SessionRunner {
    /// Create a new runner for `session`.
    pub fn new(
        session: Session,
        provider: Arc<dyn LlmProvider>,
        tools: ToolRegistry,
        event_bus: EventBus,
        context_assembler: ContextAssembler,
        config: RunnerConfig,
    ) -> Self {
        let (compaction_settings, compaction_settings_error) =
            match CompactionSettings::load(context_assembler.workspace_root()) {
                Ok(settings) => (Some(settings), None),
                Err(error) => (None, Some(error.to_string())),
            };
        Self {
            session,
            provider,
            tools,
            event_bus,
            context_assembler,
            config,
            permission_service: None,
            process_host: None,
            messages: Vec::new(),
            transcript_observer: None,
            message_observer: None,
            checkpoint_persister: None,
            compaction_provider_resolver: None,
            model_context_window_tokens: None,
            compaction_settings,
            compaction_settings_error,
            compaction_diagnostic_reported: false,
            compaction_attempted_for_context: false,
        }
    }

    /// Attach the host permission broker used by filesystem tools.
    pub fn with_permission_service(
        mut self,
        permission_service: Arc<dyn ToolPermissionService>,
    ) -> Self {
        self.permission_service = Some(permission_service);
        self
    }

    /// Attach the host background-process registry used by tools.
    pub fn with_process_host(mut self, process_host: Option<Arc<dyn ProcessHost>>) -> Self {
        self.process_host = process_host;
        self
    }

    /// Mirror every recorded message into a shared snapshot for a child
    /// supervisor. The observer is updated only after a message is part of
    /// runner history, so readers never see speculative provider chunks.
    pub fn with_transcript_observer(mut self, observer: Arc<RwLock<Vec<Message>>>) -> Self {
        if let Ok(mut snapshot) = observer.write() {
            *snapshot = self.context_assembler.messages().to_vec();
        }
        self.transcript_observer = Some(observer);
        self
    }

    /// Observe each committed runner message as soon as it is recorded.
    pub fn with_message_observer(mut self, observer: MessageObserver) -> Self {
        self.message_observer = Some(observer);
        self
    }

    /// Persist automatic checkpoints before replacing the active history.
    pub fn with_checkpoint_persister(mut self, persister: CheckpointPersister) -> Self {
        self.checkpoint_persister = Some(persister);
        self
    }

    /// Resolve an optional model override used only for compaction synthesis.
    pub fn with_compaction_provider_resolver(
        mut self,
        resolver: CompactionProviderResolver,
    ) -> Self {
        self.compaction_provider_resolver = Some(resolver);
        self
    }

    /// Supply model metadata used to derive the default 80% context threshold.
    pub fn with_model_context_window(mut self, context_window_tokens: Option<usize>) -> Self {
        self.model_context_window_tokens = context_window_tokens;
        self
    }

    /// Returns an immutable reference to the session.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Returns a mutable reference to the session.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Returns the message transcript accumulated so far this run.
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Returns the runner configuration.
    pub fn config(&self) -> &RunnerConfig {
        &self.config
    }

    /// Returns the tool definitions assembled from the registry.
    pub fn tool_definitions(&self) -> Vec<ToolDefinition> {
        self.tools.definitions()
    }

    /// Returns a reference to the tool registry.
    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    /// Returns a mutable reference to the tool registry.
    pub fn tools_mut(&mut self) -> &mut ToolRegistry {
        &mut self.tools
    }

    /// Run one multi-step turn.
    ///
    /// # Behavior
    ///
    /// 1. If `cancel_token` is already cancelled, return
    ///    [`AgentError::Cancelled`] immediately.
    /// 2. If `user_input` is `Some`, append a user message to the session.
    /// 3. Loop: assemble context, stream a completion from the provider,
    ///    publish deltas to the event bus, append the assistant message,
    ///    and — when tool calls were requested — execute them (sequentially
    ///    or concurrently per [`RunnerConfig::parallel_tool_execution`]),
    ///    publish lifecycle events, and append tool result messages.
    /// 4. Return [`TurnResult::Completed`] when the assistant emits no tool
    ///    calls, [`TurnResult::QuestionAsked`] when it invokes the
    ///    interactive `question` tool, [`AgentError::Cancelled`] on
    ///    cancellation.
    pub async fn run_turn(
        &mut self,
        user_input: Option<&str>,
        cancel_token: CancellationToken,
    ) -> Result<TurnResult, AgentError> {
        let inputs = user_input.into_iter().map(str::to_owned).collect();
        let (_tx, steer_rx) = mpsc::unbounded_channel();
        self.run_turn_with_inputs(inputs, cancel_token, steer_rx)
            .await
    }

    /// Run a turn with multiple distinct initial messages and live steering.
    pub async fn run_turn_with_inputs(
        &mut self,
        user_inputs: Vec<String>,
        cancel_token: CancellationToken,
        mut steer_rx: mpsc::UnboundedReceiver<SteerInput>,
    ) -> Result<TurnResult, AgentError> {
        let result = self
            .run_turn_inner(user_inputs, Vec::new(), cancel_token, &mut steer_rx)
            .await;
        steer_rx.close();
        while let Ok(input) = steer_rx.try_recv() {
            let _ = input.acknowledgment.send(false);
        }
        result
    }

    /// Start a turn with a control message already persisted by the server.
    /// Its stable ID is retained and acknowledged after transcript insertion.
    pub async fn run_turn_with_prepared_input(
        &mut self,
        user_inputs: Vec<String>,
        prepared: PreparedSteerInput,
        cancel_token: CancellationToken,
        mut steer_rx: mpsc::UnboundedReceiver<SteerInput>,
    ) -> Result<TurnResult, AgentError> {
        let result = self
            .run_turn_inner(user_inputs, vec![prepared], cancel_token, &mut steer_rx)
            .await;
        steer_rx.close();
        while let Ok(input) = steer_rx.try_recv() {
            let _ = input.acknowledgment.send(false);
        }
        result
    }

    async fn run_turn_inner(
        &mut self,
        user_inputs: Vec<String>,
        prepared_inputs: Vec<PreparedSteerInput>,
        cancel_token: CancellationToken,
        steer_rx: &mut mpsc::UnboundedReceiver<SteerInput>,
    ) -> Result<TurnResult, AgentError> {
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }

        for input in user_inputs {
            self.record_message(Message::user(self.session.id, input));
        }
        for input in prepared_inputs {
            self.context_assembler
                .append_system_context(&input.skill_context);
            self.record_message(input.message);
            let _ = input.acknowledgment.send(true);
        }

        let mut step_count: usize = 0;
        let mut total_usage = TokenUsage::default();
        let mut seen_steers = HashSet::new();

        loop {
            if cancel_token.is_cancelled() {
                return Err(AgentError::Cancelled);
            }
            if step_count >= self.config.max_steps {
                let final_message = self
                    .messages
                    .iter()
                    .rev()
                    .find(|m| m.role == mahcode_core::Role::Assistant)
                    .cloned()
                    .unwrap_or_else(|| {
                        Message::assistant(self.session.id, "Maximum step limit reached.")
                    });
                return Ok(TurnResult::Completed {
                    final_message,
                    steps: step_count,
                    total_usage,
                });
            }
            trace!(
                session_id = %self.session.id,
                step = step_count,
                "starting runner step"
            );

            self.drain_steers(steer_rx, &mut seen_steers).await;

            let request = self.assemble_request_with_compaction(&cancel_token).await?;

            let message = self.run_step(&request, &cancel_token).await?;

            if let Some(usage) = message.token_usage {
                total_usage.input_tokens =
                    total_usage.input_tokens.saturating_add(usage.input_tokens);
                total_usage.output_tokens = total_usage
                    .output_tokens
                    .saturating_add(usage.output_tokens);
                total_usage.reasoning_tokens = total_usage
                    .reasoning_tokens
                    .saturating_add(usage.reasoning_tokens);
                total_usage.cache_read_tokens = total_usage
                    .cache_read_tokens
                    .saturating_add(usage.cache_read_tokens);
                total_usage.cache_write_tokens = total_usage
                    .cache_write_tokens
                    .saturating_add(usage.cache_write_tokens);
            }

            self.record_message(message.clone());
            step_count += 1;

            if let Some(token_usage) = message.token_usage {
                let _ = self.event_bus.publish(SystemEvent::StepProgress {
                    session_id: self.session.id,
                    step_index: step_count.saturating_sub(1),
                    token_usage,
                    duration_ms: 0,
                });
            }

            // A steer received during generation takes effect at this safe
            // boundary. Retain any final answer and ask the model to continue.
            if message.tool_calls.is_empty() {
                let steered = self.drain_steers(steer_rx, &mut seen_steers).await;
                if steered {
                    continue;
                }
                return Ok(TurnResult::Completed {
                    final_message: message,
                    steps: step_count,
                    total_usage,
                });
            }

            // Interactive question -> hand control back to the caller without
            // executing any tool calls.
            if let Some(question_call) = message
                .tool_calls
                .iter()
                .find(|call| call.name == "question" && self.tools.has("question"))
            {
                return Ok(TurnResult::QuestionAsked {
                    question_tool_call: question_call.clone(),
                    message_id: message.id,
                    steps: step_count,
                });
            }

            if step_count >= self.config.max_steps {
                return Ok(TurnResult::Completed {
                    final_message: message,
                    steps: step_count,
                    total_usage,
                });
            }

            // If a steer arrived during generation before tools start, skip tool
            // execution completely to preempt unwanted side effects.
            if self.drain_steers(steer_rx, &mut seen_steers).await {
                for call in &message.tool_calls {
                    let _ = self.event_bus.publish(SystemEvent::ToolStarted {
                        session_id: self.session.id,
                        message_id: message.id,
                        call_id: call.id.clone(),
                        tool_name: call.name.clone(),
                        arguments: Some(call.arguments.clone()),
                    });
                    let _ = self.event_bus.publish(SystemEvent::ToolCompleted {
                        session_id: self.session.id,
                        message_id: message.id,
                        call_id: call.id.clone(),
                        is_error: true,
                        output: Some("tool execution skipped due to user steering".into()),
                        images: Vec::new(),
                    });
                    self.record_message(Message::tool(
                        self.session.id,
                        &call.id,
                        "tool execution skipped due to user steering",
                        true,
                    ));
                }
                continue;
            }

            let tool_cancel = CancellationToken::new();
            let link_cancel = cancel_token.clone();
            let link_tool = tool_cancel.clone();
            let link_task = tokio::spawn(async move {
                link_cancel.cancelled().await;
                link_tool.cancel();
            });

            let completed_results: Arc<Mutex<Vec<Option<ToolResult>>>> =
                Arc::new(Mutex::new(vec![None; message.tool_calls.len()]));

            let exec_future = self.execute_tool_calls_tracked(
                &message,
                &tool_cancel,
                Arc::clone(&completed_results),
            );

            let has_subagent = message
                .tool_calls
                .iter()
                .any(|call| matches!(call.name.as_str(), "subagent" | "spawn_agent"));

            let steer_interrupted = if has_subagent {
                // When a subagent is running, do not cancel the in-flight subagent tool.
                // Allow the subagent to complete; user steer inputs remain queued in
                // `steer_rx` and are drained immediately after tool execution finishes.
                tokio::select! {
                    biased;
                    () = wait_until_cancelled(&cancel_token) => {
                        tool_cancel.cancel();
                        link_task.abort();
                        return Err(AgentError::Cancelled);
                    }
                    exec_res = exec_future => {
                        link_task.abort();
                        if let Err(AgentError::Cancelled) = exec_res {
                            if cancel_token.is_cancelled() {
                                return Err(AgentError::Cancelled);
                            }
                        } else {
                            exec_res?;
                        }
                        None
                    }
                }
            } else {
                tokio::select! {
                    biased;
                    () = wait_until_cancelled(&cancel_token) => {
                        tool_cancel.cancel();
                        link_task.abort();
                        return Err(AgentError::Cancelled);
                    }
                    steer_opt = steer_rx.recv() => {
                        tool_cancel.cancel();
                        link_task.abort();
                        if let Some(input) = steer_opt {
                            Some(input)
                        } else {
                            return Err(AgentError::Cancelled);
                        }
                    }
                    exec_res = exec_future => {
                        link_task.abort();
                        if let Err(AgentError::Cancelled) = exec_res {
                            if cancel_token.is_cancelled() {
                                return Err(AgentError::Cancelled);
                            }
                        } else {
                            exec_res?;
                        }
                        None
                    }
                }
            };

            let tool_results: Vec<(ToolCall, ToolResult)> = {
                let mut results = completed_results.lock().unwrap();
                message
                    .tool_calls
                    .iter()
                    .enumerate()
                    .map(|(index, call)| {
                        let result = results[index].take().unwrap_or_else(|| {
                            ToolResult::error(call.id.clone(), "interrupted by user steering")
                        });
                        (call.clone(), result)
                    })
                    .collect()
            };

            for (call, result) in &tool_results {
                let _ = self.event_bus.publish(SystemEvent::ToolCompleted {
                    session_id: self.session.id,
                    message_id: message.id,
                    call_id: call.id.clone(),
                    is_error: result.is_error,
                    output: Some(result.output.clone()),
                    images: result.images.clone(),
                });
            }
            for (call, mut result) in tool_results {
                // Keep images (browser screenshots) on the recorded message.
                result.call_id = call.id;
                self.record_message(Message::from_tool_result(self.session.id, result));
            }

            if let Some(steer_input) = steer_interrupted {
                self.apply_steer(steer_input, &mut seen_steers).await;
                self.drain_steers(steer_rx, &mut seen_steers).await;
                continue;
            }

            self.drain_steers(steer_rx, &mut seen_steers).await;
        }
    }

    async fn apply_steer(&mut self, input: SteerInput, seen: &mut HashSet<MessageId>) -> bool {
        let (persisted_tx, persisted_rx) = tokio::sync::oneshot::channel();
        if input.persistence_request.send(persisted_tx).is_err()
            || !matches!(persisted_rx.await, Ok(true))
        {
            let _ = input.acknowledgment.send(false);
            return false;
        }
        if !seen.insert(input.id) {
            let _ = input.acknowledgment.send(true);
            return false;
        }
        self.context_assembler
            .append_system_context(&input.skill_context);
        let mut message = Message::user(self.session.id, input.content);
        message.id = input.id;
        self.record_message(message);
        let _ = input.acknowledgment.send(true);
        true
    }

    async fn drain_steers(
        &mut self,
        receiver: &mut mpsc::UnboundedReceiver<SteerInput>,
        seen: &mut HashSet<MessageId>,
    ) -> bool {
        let mut received = false;
        while let Ok(input) = receiver.try_recv() {
            if self.apply_steer(input, seen).await {
                received = true;
            }
        }
        received
    }

    /// Record `message` in both the runner transcript and the context
    /// assembler, so the next step is assembled from the full history.
    fn record_message(&mut self, message: Message) {
        self.compaction_attempted_for_context = false;
        self.context_assembler.push_message(message.clone());
        if let Some(observer) = &self.message_observer {
            observer(&message);
        }
        self.messages.push(message);
        if let Some(observer) = &self.transcript_observer
            && let Ok(mut snapshot) = observer.write()
        {
            snapshot.push(
                self.messages
                    .last()
                    .expect("record_message appended")
                    .clone(),
            );
        }
    }

    /// Close any assistant tool calls left unanswered when a turn was
    /// interrupted. The error result prevents replaying side effects when
    /// this session resumes; the child must inspect state before retrying.
    pub fn close_interrupted_tool_calls(&mut self, reason: &str) -> usize {
        let mut outstanding = Vec::new();
        let mut completed = HashSet::new();
        for message in self.context_assembler.messages() {
            if message.role == mahcode_core::Role::Assistant {
                for call in &message.tool_calls {
                    outstanding.push(call.id.clone());
                }
            }
            for result in &message.tool_results {
                completed.insert(result.call_id.clone());
            }
        }
        let missing: Vec<_> = outstanding
            .into_iter()
            .filter(|call_id| !completed.contains(call_id))
            .collect();
        if missing.is_empty() {
            return 0;
        }

        // One explicit error result per interrupted call. Do not execute the
        // calls again: a side effect may have completed before cancellation.
        for call_id in &missing {
            self.record_message(Message::tool(
                self.session.id,
                call_id,
                format!("Interrupted before a result was recorded: {reason}. Inspect the current state before retrying this operation."),
                true,
            ));
        }
        missing.len()
    }

    /// Stream one provider turn and materialize it into an assistant
    /// [`Message`].
    ///
    /// Thinking and content deltas are published to the event bus as they
    /// arrive; cancellation is polled between chunks.
    async fn run_step(
        &self,
        request: &CompletionRequest,
        cancel_token: &CancellationToken,
    ) -> Result<Message, AgentError> {
        let message_id = MessageId::new();
        let mut retry_count = 0;
        loop {
            if cancel_token.is_cancelled() {
                return Err(AgentError::Cancelled);
            }
            let stream_result = tokio::select! {
                result = tokio::time::timeout(
                    PROVIDER_STREAM_IDLE_TIMEOUT,
                    self.provider.stream(request),
                ) => match result {
                    Ok(result) => result,
                    Err(_) => Err(ProviderError::Stream(format!(
                        "provider did not open a response stream within {} seconds",
                        PROVIDER_STREAM_IDLE_TIMEOUT.as_secs(),
                    ))),
                },
                () = wait_until_cancelled(cancel_token) => return Err(AgentError::Cancelled),
            };
            let mut stream = match stream_result {
                Ok(stream) => stream,
                Err(error) => {
                    self.retry_provider_error(message_id, cancel_token, &mut retry_count, error)
                        .await?;
                    continue;
                }
            };
            // Keep attempt-local state. Nothing is committed to the transcript
            // or executed until the stream finishes successfully.
            let mut accumulator = StreamAccumulator::new(self.session.id);
            let mut stream_error = None;

            loop {
                let next = tokio::select! {
                    item = tokio::time::timeout(PROVIDER_STREAM_IDLE_TIMEOUT, stream.next()) => {
                        match item {
                            Ok(item) => item,
                            Err(_) => {
                                stream_error = Some(ProviderError::Stream(format!(
                                    "provider stream sent no event for {} seconds",
                                    PROVIDER_STREAM_IDLE_TIMEOUT.as_secs(),
                                )));
                                break;
                            }
                        }
                    },
                    () = wait_until_cancelled(cancel_token) => return Err(AgentError::Cancelled),
                };
                let Some(chunk_result) = next else {
                    break;
                };
                if cancel_token.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                let chunk = match chunk_result {
                    Ok(chunk) => chunk,
                    Err(error) => {
                        stream_error = Some(error);
                        break;
                    }
                };
                match &chunk {
                    StreamChunk::Thinking(delta) => {
                        let _ = self.event_bus.publish(SystemEvent::ThinkingDelta {
                            session_id: self.session.id,
                            message_id,
                            delta: delta.clone(),
                        });
                    }
                    StreamChunk::Content(delta) => {
                        let _ = self.event_bus.publish(SystemEvent::TokenDelta {
                            session_id: self.session.id,
                            message_id,
                            delta: delta.clone(),
                        });
                    }
                    StreamChunk::ToolCall(ToolCallDelta {
                        id: Some(id),
                        name: Some(name),
                        ..
                    }) => {
                        let _ = self.event_bus.publish(SystemEvent::ToolCallPending {
                            session_id: self.session.id,
                            message_id,
                            call_id: id.clone(),
                            tool_name: name.clone(),
                        });
                    }
                    StreamChunk::ToolCall(_) | StreamChunk::Usage(_) | StreamChunk::Done(_) => {}
                }
                accumulator.process_chunk(chunk)?;
            }

            if let Some(error) = stream_error {
                self.retry_provider_error(message_id, cancel_token, &mut retry_count, error)
                    .await?;
                continue;
            }

            let mut message = accumulator.into_message();
            message.id = message_id;
            trace!(
                session_id = %self.session.id,
                message_id = %message.id,
                "assistant turn materialized"
            );
            return Ok(message);
        }
    }

    async fn retry_provider_error(
        &self,
        message_id: MessageId,
        cancel_token: &CancellationToken,
        retry_count: &mut usize,
        error: ProviderError,
    ) -> Result<(), AgentError> {
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        if !is_retryable_provider_error(&error) || *retry_count >= self.config.max_provider_retries
        {
            return Err(AgentError::Provider(error));
        }

        *retry_count += 1;
        let delay_seconds = (*retry_count + 2) as u64;
        let _ = self.event_bus.publish(SystemEvent::ProviderRetry {
            session_id: self.session.id,
            message_id,
            attempt: *retry_count,
            max_retries: self.config.max_provider_retries,
            error: error.to_string(),
            retry_in_seconds: delay_seconds,
        });

        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(delay_seconds)) => {}
            () = wait_until_cancelled(cancel_token) => return Err(AgentError::Cancelled),
        }
        if cancel_token.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        Ok(())
    }

    /// Execute every tool call in `assistant_message` while tracking results
    /// in `completed_results`. Cancellation (either from turn cancellation
    /// or from a steering interrupt) aborts in-flight tools immediately.
    async fn execute_tool_calls_tracked(
        &self,
        assistant_message: &Message,
        tool_cancel: &CancellationToken,
        completed_results: Arc<Mutex<Vec<Option<ToolResult>>>>,
    ) -> Result<(), AgentError> {
        if tool_cancel.is_cancelled() {
            return Err(AgentError::Cancelled);
        }

        let message_id = assistant_message.id;
        let workspace_dir = self.context_assembler.workspace_root().to_path_buf();
        let call_count = assistant_message.tool_calls.len();

        // Announce every invocation before any tool starts running.
        for call in &assistant_message.tool_calls {
            let arguments = Some(call.arguments.clone());
            let _ = self.event_bus.publish(SystemEvent::ToolStarted {
                session_id: self.session.id,
                message_id,
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                arguments,
            });
        }

        let base_ctx = ToolContext {
            session_id: self.session.id,
            message_id,
            workspace_dir,
            cancellation_flag: tool_cancel.flag(),
            permission_service: self.permission_service.as_ref().map(Arc::clone),
            permission_prompt_session_id: self.session.parent_session_id,
            process_host: self.process_host.clone(),
            permission_mode: self.config.permission_mode,
        };

        let execute_one = |index: usize, call: ToolCall| {
            let ctx = base_ctx.clone();
            let results = Arc::clone(&completed_results);
            async move {
                let exec_result = tokio::select! {
                    result = self.tools.execute(&ctx, &call) => result,
                    () = tool_cancel.cancelled() => return Err(AgentError::Cancelled),
                };
                let tool_res = match exec_result {
                    Ok(result) => result,
                    Err(ToolError::Cancelled) => return Err(AgentError::Cancelled),
                    Err(error) => ToolResult::error(call.id.clone(), error.to_string()),
                };
                if let Ok(mut lock) = results.lock() {
                    lock[index] = Some(tool_res);
                }
                Ok(())
            }
        };

        if self.config.parallel_tool_execution && call_count > 1 {
            let futures: Vec<_> = assistant_message
                .tool_calls
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, call)| execute_one(i, call))
                .collect();
            let outcomes = tokio::select! {
                outcomes = join_all(futures) => outcomes,
                () = tool_cancel.cancelled() => return Err(AgentError::Cancelled),
            };
            for outcome in outcomes {
                if let Err(AgentError::Cancelled) = outcome {
                    return Err(AgentError::Cancelled);
                }
            }
        } else {
            for (index, call) in assistant_message.tool_calls.iter().enumerate() {
                if tool_cancel.is_cancelled() {
                    return Err(AgentError::Cancelled);
                }
                execute_one(index, call.clone()).await?;
            }
        }
        Ok(())
    }
}

fn is_retryable_provider_error(error: &ProviderError) -> bool {
    match error {
        ProviderError::Http(error) => {
            error.is_connect()
                || error.is_timeout()
                || error.is_body()
                || error
                    .status()
                    .is_some_and(|status| status.as_u16() == 429 || status.is_server_error())
        }
        ProviderError::Stream(_) | ProviderError::RateLimit(_) => true,
        ProviderError::ApiError { status, .. } => *status == 429 || (500..600).contains(status),
        ProviderError::Json(_)
        | ProviderError::Authentication(_)
        | ProviderError::InvalidRequest(_)
        | ProviderError::RemoteApi(_)
        | ProviderError::Io(_)
        | ProviderError::Other(_) => false,
    }
}

async fn wait_until_cancelled(cancel_token: &CancellationToken) {
    while !cancel_token.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
