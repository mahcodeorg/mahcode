//! Applies parsed engine events to one external-engine turn: transcript
//! accumulation, tool cards, subagent children (Antigravity transcript-based,
//! Claude-style inline and Codex collab agents keyed by thread id) and turn
//! accounting.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use mahcode_core::{ProcessEngine, ProcessHost, SessionId, SystemEvent, TokenUsage};

use crate::AppState;
use crate::antigravity_tasks::{apply_task_messages, register_from_tool_output};
use crate::claude_stream::is_claude_subagent_tool;
use crate::claude_tasks::{finish_from_notification, register_from_tool_result};
use crate::dispatch_external::ExternalEngineKind;
use crate::external_inline_subagents::InlineSubagents;
use crate::external_stream::ExternalEngineEvent;
use crate::external_subagents::ExternalSubagentTracker;
use crate::external_turn::{TurnAccum, call_id, elapsed_ms, is_fuller_args, subagent_arguments, subagent_output};

/// How long a finished engine may stay quiet before its stdin is closed
/// (covers a background subagent finishing without a follow-up turn).
pub const QUIET_CLOSE_AFTER: Duration = Duration::from_secs(20);

/// Silence allowed in the middle of an engine turn (something streamed since
/// the last `result`, e.g. a woken turn waiting on the model) before stdin is
/// closed. Never applies while a top-level tool call is still running: a long
/// Bash call streams nothing, and closing stdin then aborts it and drops any
/// message the user sends meanwhile.
pub const MID_TURN_QUIET_CLOSE: Duration = Duration::from_secs(5 * 60);

/// Claude Code folds a steer that arrives mid-turn into the running turn and
/// emits a single `result` for both prompts. After a `result`, this much
/// silence with prompts still "unanswered" means they were merged.
pub const STEER_MERGE_GRACE: Duration = Duration::from_secs(3);

/// Engine silence (and, for Antigravity children, no child transcript
/// growth) after which children still running are assumed lost (their
/// completion was never reported) and stopped, so the turn ends.
pub const CHILD_STALL_LIMIT: Duration = Duration::from_secs(30 * 60);

const CODEX_EXIT_REASON: &str = "Stopped: the Codex process exited before this agent reported back.";

const CHILD_STALL_REASON: &str = "Stopped: the engine stopped reporting on this subagent.";

pub struct TurnState {
    pub engine: ExternalEngineKind,
    pub session_id: SessionId,
    pub conversation_id: Option<String>,
    pub accum: TurnAccum,
    pub tracker: ExternalSubagentTracker,
    pub inline: InlineSubagents,
    pub prompts_sent: usize,
    /// Self-started Claude turns still owed a `result`: each background
    /// child of the session that finishes makes the engine wake up and
    /// answer it, and that `result` must not count as a user prompt's.
    pub wakes_expected: usize,
    pub results: usize,
    pub turn_succeeded: bool,
    /// Prompt size of the session's latest own model call this turn (Claude).
    pub context_tokens: Option<u64>,
    pub started: Instant,
    pub last_activity: Instant,
    /// Tool arguments by call id, captured at `ToolStarted` so `ToolCompleted`
    /// can register Antigravity background tasks with their `cwd`.
    pub tool_args: HashMap<String, serde_json::Value>,
    /// Claude Code tool arguments by call id (`tool_use_id`), captured at
    /// `CallStarted` so `CallFinished` can register Bash background shells.
    pub claude_tool_args: HashMap<String, serde_json::Value>,
    /// The most recent engine event was a `result` (nothing streamed since).
    pub quiet_after_result: bool,
    /// Top-level tool calls started but not yet finished in the current
    /// engine turn (cleared by `result`).
    pub open_calls: HashSet<String>,
    /// Calls a forced message interrupted: their error is not a failure.
    pub cut_calls: HashSet<String>,
    /// The engine streamed turn output (text, thinking, tool calls) since
    /// its last `result`: a turn is in progress.
    pub mid_turn: bool,
    /// An interrupt was sent while a turn was in progress, so the next
    /// failed `result` is that turn being stopped, not a real error.
    pub interrupt_pending: bool,
    /// Open top-level calls that only wait for other work
    /// ([`crate::claude_wait::is_wait_call`]): safe to interrupt.
    pub waiting_calls: HashSet<String>,
    /// Claude Code's live background tasks (shells, monitors, agents), from
    /// its latest `background_tasks_changed`. The CLI outlives stdin EOF
    /// until they finish, so stdin stays open meanwhile: a message sent then
    /// is answered right away instead of after the task.
    pub background_tasks: usize,
    /// Previous cumulative `result.usage` from Antigravity, so subsequent turns
    /// store per-turn deltas instead of cumulative conversation totals.
    pub prev_agy_cumulative_usage: Option<TokenUsage>,
    /// Per-turn namespace for Codex item ids, which restart at `item_0` in
    /// every `codex exec` process while `tool_calls.id` is a global key.
    pub call_ns: String,
    /// Silence that stops running children ([`CHILD_STALL_LIMIT`]).
    pub child_stall_limit: Duration,
    /// Last non-success result text reported by the engine, if any.
    pub last_error: Option<String>,
    /// Text in the most recent final response, excluding thinking and tool output.
    pub final_text: String,
    /// All reply text sent live since the last `result`, across tool calls.
    streamed_text: String,
    /// Children woken by an in-flight `send_message` step (`step_index -> (child_id, prev_status)`),
    /// kept so a failed `send_message` can restore the previous status.
    pub woken_by_step: HashMap<usize, (SessionId, mahcode_core::SessionStatus)>,
}

impl TurnState {
    pub fn new(engine: ExternalEngineKind, session_id: SessionId, conversation_id: Option<String>) -> Self {
        let mut tracker = ExternalSubagentTracker::new(engine, session_id);
        if engine == ExternalEngineKind::Antigravity
            && let Some(conv) = conversation_id.as_deref()
        {
            tracker.watch_parent(conv);
        }
        Self {
            engine,
            session_id,
            conversation_id,
            accum: TurnAccum::default(),
            tracker,
            inline: InlineSubagents::new(session_id),
            prompts_sent: 0,
            wakes_expected: 0,
            results: 0,
            turn_succeeded: false,
            context_tokens: None,
            started: Instant::now(),
            last_activity: Instant::now(),
            tool_args: HashMap::new(),
            claude_tool_args: HashMap::new(),
            quiet_after_result: false,
            interrupt_pending: false,
            waiting_calls: HashSet::new(),
            background_tasks: 0,
            open_calls: HashSet::new(),
            cut_calls: HashSet::new(),
            mid_turn: false,
            prev_agy_cumulative_usage: None,
            call_ns: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            child_stall_limit: CHILD_STALL_LIMIT,
            last_error: None,
            final_text: String::new(),
            streamed_text: String::new(),
            woken_by_step: HashMap::new(),
        }
    }

    /// Every prompt has been answered and no engine subagent is still
    /// working: closing stdin lets the engine exit. Antigravity may emit a
    /// `result` while its `invoke_subagent` children still run (they report
    /// back later), so tracked children keep the engine alive as well as
    /// inline (background Claude) ones.
    pub fn done(&self) -> bool {
        self.results >= self.expected_results() && !self.has_running_children() && self.background_tasks == 0
    }

    /// Every running top-level call only waits for other work (and at least
    /// one is running): interrupting loses nothing.
    pub fn only_waiting(&self) -> bool {
        !self.open_calls.is_empty() && self.open_calls.iter().all(|id| self.waiting_calls.contains(id))
    }

    fn has_running_children(&self) -> bool {
        self.inline.has_running() || self.tracker.has_running()
    }

    /// `result`s owed: one per prompt sent plus one per background wake.
    fn expected_results(&self) -> usize {
        self.prompts_sent + self.wakes_expected
    }

    /// Periodic housekeeping. Returns `true` when stdin should be closed.
    pub fn tick(&mut self, state: &AppState) -> bool {
        // A working Antigravity child grows its own transcript: that is
        // activity even while the parent engine prints nothing.
        if self.tracker.has_running() && self.tracker.poll(state) {
            self.last_activity = Instant::now();
        }
        if self.has_running_children() && self.last_activity.elapsed() >= self.child_stall_limit {
            tracing::warn!(session_id = %self.session_id, "engine silent with subagents running: stopping them");
            self.inline.finish_all(state, false, Some(CHILD_STALL_REASON));
            self.tracker.finish_all(state, false, Some(CHILD_STALL_REASON));
            return true;
        }
        if self.prompts_were_merged() {
            self.results = self.expected_results();
            return self.done();
        }
        // A wake the engine never started must not hold the turn open, but
        // every user prompt still needs its answer. Antigravity children
        // finishing add no expected wake: whether agy self-wakes to read their
        // report is not reliable, so this quiet close covers both outcomes.
        let quiet_limit = if self.mid_turn { MID_TURN_QUIET_CLOSE } else { QUIET_CLOSE_AFTER };
        self.results > 0
            && self.results >= self.prompts_sent
            && !self.has_running_children()
            && self.background_tasks == 0
            && self.open_calls.is_empty()
            && self.last_activity.elapsed() >= quiet_limit
    }

    /// Track whether an engine turn is in progress and which top-level tool
    /// calls are still running, so the quiet close never cuts a turn short.
    fn track_progress(&mut self, event: &ExternalEngineEvent) {
        match event {
            ExternalEngineEvent::CallStarted { call_id, tool_name, parameters, scope: None } => {
                self.open_calls.insert(call_id.clone());
                if self.engine == ExternalEngineKind::ClaudeCode && crate::claude_wait::is_wait_call(tool_name, parameters) {
                    self.waiting_calls.insert(call_id.clone());
                } else {
                    self.waiting_calls.remove(call_id);
                }
            }
            ExternalEngineEvent::CallFinished { call_id, scope: None, .. } => {
                self.open_calls.remove(call_id);
                self.waiting_calls.remove(call_id);
            }
            ExternalEngineEvent::ToolStarted { step_index, .. } => {
                self.open_calls.insert(format!("step:{step_index}"));
            }
            ExternalEngineEvent::ToolCompleted { step_index, .. } | ExternalEngineEvent::ToolFailed { step_index, .. } => {
                self.open_calls.remove(&format!("step:{step_index}"));
            }
            ExternalEngineEvent::Result { .. } => {
                self.open_calls.clear();
                self.waiting_calls.clear();
                self.mid_turn = false;
                return;
            }
            ExternalEngineEvent::ContentDelta { .. }
            | ExternalEngineEvent::ThinkingDelta { .. }
            | ExternalEngineEvent::CallStarted { .. }
            | ExternalEngineEvent::CallFinished { .. }
            | ExternalEngineEvent::ScopedContent { .. }
            | ExternalEngineEvent::ScopedThinking { .. }
            | ExternalEngineEvent::SubagentStarted { .. }
            | ExternalEngineEvent::SubagentLaunched { .. } => {}
            _ => return,
        }
        self.mid_turn = true;
    }

    /// Claude Code absorbed a steer (or a background wake) into the turn that
    /// was already running, so it will never get its own `result`.
    fn prompts_were_merged(&self) -> bool {
        self.engine == ExternalEngineKind::ClaudeCode
            && self.quiet_after_result
            && self.results > 0
            && self.results < self.expected_results()
            && !self.inline.has_running()
            && self.last_activity.elapsed() >= STEER_MERGE_GRACE
    }

    /// An interrupt was written ahead of a steer. Call before
    /// [`Self::note_prompt_sent`] for that steer. When nothing was running the
    /// engine emits no extra `result`, so nothing is expected.
    pub fn note_interrupt_sent(&mut self) {
        self.interrupt_pending = self.mid_turn || self.results < self.expected_results();
    }

    /// A user message was forwarded to the running engine.
    pub fn note_prompt_sent(&mut self) {
        self.prompts_sent += 1;
        self.final_text.clear();
        self.quiet_after_result = false;
        self.last_activity = Instant::now();
    }

    /// Stop every child (cancel, crash, exit).
    pub fn finish_children(&mut self, state: &AppState, success: bool, reason: Option<&str>) {
        self.tracker.finish_all(state, success, reason);
        self.inline.finish_all(state, success, reason);
    }

    /// Children still running when the engine process has exited. Codex
    /// shuts its agents down with `codex exec`, so one that never reported is
    /// stopped, not completed, even when the parent turn succeeded.
    pub fn finish_children_at_exit(&mut self, state: &AppState, turn_succeeded: bool) {
        if self.engine == ExternalEngineKind::Codex {
            self.finish_children(state, false, Some(CODEX_EXIT_REASON));
        } else {
            self.finish_children(state, turn_succeeded, (!turn_succeeded).then_some("Stopped: the parent engine process exited."));
        }
    }

    /// Apply one event. Returns `true` when stdin should be closed now.
    pub fn apply(&mut self, state: &AppState, event: ExternalEngineEvent) -> bool {
        if let ExternalEngineEvent::RateLimit { windows } = event {
            crate::claude_quota::record_live_windows_shared(windows);
            return false;
        }
        self.last_activity = Instant::now();
        if let ExternalEngineEvent::ContextTokens { tokens } = event {
            self.context_tokens = Some(tokens);
            return false;
        }
        let interrupted = matches!(&event, ExternalEngineEvent::Result { status, .. } if self.interrupt_pending && status != "SUCCESS");
        if matches!(event, ExternalEngineEvent::Result { .. }) {
            self.interrupt_pending = false;
        }
        if self.quiet_after_result && matches!(&event,
            ExternalEngineEvent::ContentDelta { .. } | ExternalEngineEvent::CallStarted { scope: None, .. }
                | ExternalEngineEvent::ToolStarted { .. } | ExternalEngineEvent::Result { .. })
        {
            self.final_text.clear();
        }
        // The steer behind an interrupt is answered next: no merge grace.
        self.quiet_after_result = matches!(event, ExternalEngineEvent::Result { .. }) && !interrupted;
        self.track_progress(&event);
        let event = match self.engine {
            ExternalEngineKind::Codex => match self.codex_call(state, event) {
                Some(event) => event,
                None => return false,
            },
            _ => event,
        };
        let (session_id, engine) = (self.session_id, self.engine);
        let step_id = |conv: Option<&str>, step: usize| call_id(engine, conv, session_id, step);
        match event {
            ExternalEngineEvent::Init { conversation_id: Some(cid) } => {
                if self.conversation_id.as_deref() != Some(cid.as_str()) {
                    let _ = state.db.bind_engine_conversation(&session_id, engine.key(), &cid);
                }
                if engine == ExternalEngineKind::Antigravity {
                    self.tracker.watch_parent(&cid);
                }
                self.conversation_id = Some(cid);
            }
            ExternalEngineEvent::Init { conversation_id: None } => {}
            ExternalEngineEvent::ToolStarted { step_index, tool_name, parameters } => {
                self.final_text.clear();
                let id = step_id(self.conversation_id.as_deref(), step_index);
                if engine == ExternalEngineKind::Antigravity
                    && tool_name == "send_message"
                    && let Some(recipient) = send_message_recipient(Some(&parameters), None)
                    && let Some(woken) = self.tracker.wake(state, &recipient)
                {
                    self.woken_by_step.insert(step_index, woken);
                }
                self.accum.tool_started(state, session_id, id.clone(), tool_name, parameters.clone());
                self.tool_args.insert(id, parameters);
            }
            ExternalEngineEvent::ToolCompleted { step_index, tool_name, output, duration_seconds, parameters } => {
                let id = step_id(self.conversation_id.as_deref(), step_index);
                if let Some(params) = parameters {
                    if self.tool_args.get(&id).is_none_or(|curr| is_fuller_args(&params, curr)) {
                        self.tool_args.insert(id.clone(), params.clone());
                    }
                    self.accum.update_tool_args(state, session_id, &id, &tool_name, params);
                }
                if self.engine == ExternalEngineKind::Antigravity {
                    if needs_transcript_args(&tool_name, self.tool_args.get(&id))
                        && let Some(full) = self
                            .conversation_id
                            .as_deref()
                            .and_then(|cid| crate::antigravity_history::lookup_tool_call_args(cid, &id))
                        && self.tool_args.get(&id).is_none_or(|curr| is_fuller_args(&full, curr))
                    {
                        self.tool_args.insert(id.clone(), full.clone());
                        self.accum.update_tool_args(state, session_id, &id, &tool_name, full);
                    }
                    if tool_name == "send_message" {
                        self.woken_by_step.remove(&step_index);
                        if let Some(recipient) = send_message_recipient(self.tool_args.get(&id), Some(&output)) {
                            self.tracker.wake(state, &recipient);
                        }
                    }
                    let args = self.tool_args.get(&id).cloned().unwrap_or_default();
                    let _ = register_from_tool_output(&state.processes, session_id, Some(&id), &args, &output);
                    apply_task_messages(&state.processes, session_id, &output);
                }
                self.accum.tool_finished(state, session_id, id, tool_name, output, false, duration_seconds);
            }
            ExternalEngineEvent::ToolFailed { step_index, tool_name, error } => {
                if engine == ExternalEngineKind::Antigravity
                    && tool_name == "send_message"
                    && let Some((child_id, prev)) = self.woken_by_step.remove(&step_index)
                {
                    self.tracker.cancel_wake(state, child_id, prev);
                }
                let id = step_id(self.conversation_id.as_deref(), step_index);
                self.accum.tool_finished(state, session_id, id, tool_name, error, true, None);
            }
            ExternalEngineEvent::SubagentStarted { step_index, tool_name, children } => {
                let id = step_id(self.conversation_id.as_deref(), step_index);
                self.accum.tool_started(state, session_id, id, tool_name, subagent_arguments(&children));
            }
            ExternalEngineEvent::SubagentLaunched { step_index, tool_name, children, duration_seconds } => {
                let id = step_id(self.conversation_id.as_deref(), step_index);
                if !self.accum.tool_calls.iter().any(|t| t.id == id) {
                    self.accum.tool_started(state, session_id, id.clone(), tool_name.clone(), subagent_arguments(&children));
                }
                self.accum.tool_finished(state, session_id, id.clone(), tool_name, subagent_output(&children), false, duration_seconds);
                self.tracker.register(state, &id, &children, None);
            }
            ExternalEngineEvent::SystemMessage { .. } => {
                self.tracker.poll(state);
            }
            ExternalEngineEvent::CallPending { call_id, tool_name } => {
                let message_id = self.accum.message_id;
                let _ = state.event_bus.publish(SystemEvent::ToolCallPending { session_id, message_id, call_id, tool_name });
            }
            ExternalEngineEvent::CallStarted { call_id, tool_name, parameters, scope: Some(scope) } => {
                self.inline.tool_started(state, &scope, call_id, tool_name, parameters);
            }
            ExternalEngineEvent::CallStarted { call_id, tool_name, parameters, scope: None } => {
                self.final_text.clear();
                if self.engine == ExternalEngineKind::ClaudeCode {
                    self.claude_tool_args.insert(call_id.clone(), parameters.clone());
                }
                // Codex `Agent` cards spawn their children by thread id
                // (`CodexAgentSpawned`), not by call id.
                let spawns = self.engine != ExternalEngineKind::Codex && is_claude_subagent_tool(&tool_name);
                self.accum.tool_started(state, session_id, call_id.clone(), tool_name, parameters.clone());
                if spawns {
                    self.inline.spawn(state, &call_id, &parameters, None);
                }
            }
            ExternalEngineEvent::CallFinished { call_id, output, is_error, scope: Some(scope) } => {
                self.inline.tool_finished(state, &scope, call_id, output, is_error);
            }
            ExternalEngineEvent::CallFinished { call_id, output, is_error, scope: None } => {
                // The transcript shows this text as interrupted, not failed.
                let output = if self.cut_calls.remove(&call_id) && is_error {
                    "interrupted by the user's message".to_string()
                } else {
                    output
                };
                if self.engine == ExternalEngineKind::ClaudeCode {
                    let args = self
                        .claude_tool_args
                        .get(&call_id)
                        .cloned()
                        .unwrap_or_default();
                    let _ = register_from_tool_result(
                        &state.processes,
                        session_id,
                        &call_id,
                        &args,
                        &output,
                    );
                }
                let name = self
                    .accum
                    .tool_calls
                    .iter()
                    .find(|t| t.id == call_id)
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "tool".into());
                let output = self.inline.spawn_result(state, &call_id, &output, is_error).unwrap_or(output);
                self.accum.tool_finished(state, session_id, call_id, name, output, is_error, None);
            }
            ExternalEngineEvent::ScopedContent { scope, delta } => self.inline.content(state, &scope, delta, false),
            ExternalEngineEvent::ScopedThinking { scope, delta } => self.inline.content(state, &scope, delta, true),
            ExternalEngineEvent::TaskStarted { call_id, task_id } => {
                // A background Bash shell (not a subagent) also raises
                // task_started; it is tracked as a process, not a child.
                if self.engine == ExternalEngineKind::ClaudeCode
                    && host_has_background_shell(&state.processes, session_id, &call_id)
                {
                    return false;
                }
                self.inline.set_task_id(&call_id, task_id);
            }
            ExternalEngineEvent::BackgroundTasks { task_ids } => {
                self.background_tasks = task_ids.len();
                self.inline.reconcile_background(state, &task_ids);
            }
            ExternalEngineEvent::TaskFinished { call_id, success, summary, status } => {
                if self.engine == ExternalEngineKind::ClaudeCode
                    && finish_from_notification(
                        &state.processes,
                        session_id,
                        &call_id,
                        status.as_deref().unwrap_or(""),
                        summary.as_deref(),
                    )
                {
                    return false;
                }
                // A foreground child ends with its own tool result (which keeps
                // the card -> child link); the engine sends no wake for it.
                if !self.inline.is_background(&call_id) {
                    return false;
                }
                if self.inline.is_background_root_child(&call_id) {
                    self.wakes_expected += 1;
                }
                self.inline.finish(state, &call_id, success, summary);
            }
            ExternalEngineEvent::CodexAgentSpawned { call_id, thread_ids, prompt, output, is_error } => {
                self.codex_agent_spawned(state, call_id, thread_ids, prompt, output, is_error);
            }
            ExternalEngineEvent::CodexAgentsUpdated { states, closed } => self.codex_agents_updated(state, states, closed),
            ExternalEngineEvent::ThinkingDelta { delta } => {
                self.accum.split_after_tools(state, session_id, &delta);
                self.accum.mark_started();
                self.accum.thinking.push_str(&delta);
                let _ = state.event_bus.publish(SystemEvent::ThinkingDelta { session_id, message_id: self.accum.message_id, delta });
            }
            ExternalEngineEvent::ContentDelta { delta } => {
                self.final_text.push_str(&delta);
                self.streamed_text.push_str(&delta);
                self.accum.split_after_tools(state, session_id, &delta);
                self.accum.mark_started();
                self.accum.content.push_str(&delta);
                if self.engine == ExternalEngineKind::Antigravity {
                    apply_task_messages(&state.processes, session_id, &delta);
                }
                let _ = state.event_bus.publish(SystemEvent::TokenDelta { session_id, message_id: self.accum.message_id, delta });
            }
            ExternalEngineEvent::RateLimit { .. } | ExternalEngineEvent::ContextTokens { .. } => {}
            ExternalEngineEvent::Result { usage, .. } if interrupted => {
                // The stopped turn: it is answered (counted) but is neither an
                // error nor the end of the user's turn.
                self.streamed_text.clear();
                if usage.is_some() { self.accum.usage = usage.map(|u| self.with_context(u)); }
                self.accum.flush(state, session_id);
                self.results += 1;
                return self.done();
            }
            ExternalEngineEvent::Result { response, status, usage } => {
                if !response.trim().is_empty() { self.final_text = response.clone(); }
                // A reply nobody streamed is saved and sent live; one already
                // shown, even before a later tool call, is not repeated.
                let shown = std::mem::take(&mut self.streamed_text).trim_end().ends_with(response.trim());
                if !shown && self.accum.content.is_empty() && self.accum.tool_calls.is_empty() {
                    self.accum.mark_started();
                    self.accum.content = response.clone();
                    let _ = state.event_bus.publish(SystemEvent::TokenDelta { session_id, message_id: self.accum.message_id, delta: response.clone() });
                }
                if let Some(usage) = usage {
                    let usage = self.with_context(usage);
                    self.accum.usage = Some(if self.engine == ExternalEngineKind::Antigravity {
                        self.normalize_agy_usage(usage)
                    } else if self.engine == ExternalEngineKind::Codex {
                        codex_turn_usage(usage, self.conversation_id.as_deref().and_then(crate::codex_rollout::thread_context))
                    } else {
                        usage
                    });
                }
                self.turn_succeeded = status == "SUCCESS";
                self.last_error = (status != "SUCCESS" && !response.trim().is_empty()).then_some(response.clone());
                self.accum.flush(state, session_id);
                if self.engine == ExternalEngineKind::Antigravity {
                    apply_task_messages(&state.processes, session_id, &response);
                }
                let _ = state.event_bus.publish(SystemEvent::TurnCompleted { session_id, duration_ms: elapsed_ms(self.started) });
                self.results += 1;
                return self.done();
            }
        }
        false
    }
    /// Stamp the turn's summed usage with the latest own call's prompt size.
    fn with_context(&mut self, mut usage: TokenUsage) -> TokenUsage {
        if let Some(tokens) = self.context_tokens.take() {
            usage.context_tokens = Some(tokens);
        }
        usage
    }

    /// Namespace a Codex item id for this turn; a repeated start of a call
    /// already shown only refreshes its arguments (`None` = consumed).
    fn codex_call(&mut self, state: &AppState, event: ExternalEngineEvent) -> Option<ExternalEngineEvent> {
        let scoped = |raw: &str| format!("codex-{}-{raw}", self.call_ns);
        match event {
            ExternalEngineEvent::CallStarted { call_id, tool_name, parameters, scope } => {
                let call_id = scoped(&call_id);
                if self.accum.tool_calls.iter().any(|t| t.id == call_id) {
                    self.accum.update_tool_args(state, self.session_id, &call_id, &tool_name, parameters);
                    return None;
                }
                Some(ExternalEngineEvent::CallStarted { call_id, tool_name, parameters, scope })
            }
            ExternalEngineEvent::CallFinished { call_id, output, is_error, scope } => {
                Some(ExternalEngineEvent::CallFinished { call_id: scoped(&call_id), output, is_error, scope })
            }
            ExternalEngineEvent::CodexAgentSpawned { call_id, thread_ids, prompt, output, is_error } => {
                Some(ExternalEngineEvent::CodexAgentSpawned { call_id: scoped(&call_id), thread_ids, prompt, output, is_error })
            }
            other => Some(other),
        }
    }

    /// Antigravity's `result.usage` is cumulative across the entire
    /// conversation; convert it to a per-turn delta and use the latest
    /// `PLANNER_RESPONSE` context size (`input_tokens + cache_read_tokens`)
    /// from the transcript on disk for `input_tokens`.
    fn normalize_agy_usage(&mut self, cumulative: TokenUsage) -> TokenUsage {
        let mut delta = match self.prev_agy_cumulative_usage.as_ref() {
            Some(prev) => TokenUsage {
                input_tokens: cumulative.input_tokens.saturating_sub(prev.input_tokens),
                output_tokens: cumulative.output_tokens.saturating_sub(prev.output_tokens),
                reasoning_tokens: cumulative.reasoning_tokens.saturating_sub(prev.reasoning_tokens),
                cache_read_tokens: cumulative.cache_read_tokens.saturating_sub(prev.cache_read_tokens),
                cache_write_tokens: cumulative.cache_write_tokens.saturating_sub(prev.cache_write_tokens),
                cost_nanos: cumulative.cost_nanos.saturating_sub(prev.cost_nanos),
                list_cost_nanos: cumulative.list_cost_nanos.saturating_sub(prev.list_cost_nanos),
                ..Default::default()
            },
            None => cumulative,
        };
        self.prev_agy_cumulative_usage = Some(cumulative);
        if let Some(ctx) = self
            .conversation_id
            .as_deref()
            .and_then(crate::antigravity_history::latest_context_tokens)
        {
            delta.input_tokens = ctx;
            delta.context_tokens = (ctx > 0).then_some(ctx);
        }
        delta
    }
}

/// Codex's `turn.completed.usage.input_tokens` sums the prompt of every model
/// call in the turn, so it is replaced by the real context of the last call
/// (from the thread's rollout file). Without a rollout the context is
/// unknown and `input_tokens` is reported as 0 rather than a wrong number.
pub(crate) fn codex_turn_usage(mut usage: TokenUsage, context: Option<crate::codex_rollout::RolloutContext>) -> TokenUsage {
    usage.input_tokens = context.map_or(0, |c| c.context_tokens);
    usage.cache_read_tokens = usage.cache_read_tokens.min(usage.input_tokens);
    usage.context_tokens = (usage.input_tokens > 0).then_some(usage.input_tokens);
    usage
}

/// `true` when an Antigravity file-mutation tool's live args are missing
/// the diff/content keys needed to render its card.
fn needs_transcript_args(tool_name: &str, args: Option<&serde_json::Value>) -> bool {
    let missing = |keys: &[&str]| {
        let Some(obj) = args.and_then(|v| v.as_object()) else {
            return true;
        };
        keys.iter().any(|k| !obj.contains_key(*k))
    };
    match tool_name {
        "edit_file" => {
            let has_edits = args
                .and_then(|v| v.get("Edits"))
                .and_then(|v| v.as_array())
                .is_some_and(|a| !a.is_empty());
            missing(&["Target", "Replacement"]) && !has_edits
        }
        "replace_file_content" => missing(&["TargetContent", "ReplacementContent"]),
        "multi_replace_file_content" => missing(&["ReplacementChunks"]),
        "write_file" => missing(&["Content"]),
        "write_to_file" => missing(&["CodeContent"]),
        "send_message" => missing(&["Recipient"]),
        _ => false,
    }
}

/// Extract the recipient conversation UUID from `send_message` arguments or
/// its `"Message sent to \"<id>\"."` output.
fn send_message_recipient(args: Option<&serde_json::Value>, output: Option<&str>) -> Option<String> {
    if let Some(recipient) = args
        .and_then(|v| v.get("Recipient"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(recipient.to_string());
    }
    let prefix = "Message sent to \"";
    let rest = output?.split_once(prefix)?.1;
    let id = rest.split_once('"')?.0.trim();
    (!id.is_empty()).then(|| id.to_string())
}

/// `true` when a running background process of `session_id` was started by the
/// Claude Code Bash call `call_id` (i.e. it is a background shell, not a
/// subagent).
fn host_has_background_shell(host: &dyn ProcessHost, session_id: SessionId, call_id: &str) -> bool {
    host.list(session_id)
        .iter()
        .any(|process| process.engine == ProcessEngine::ClaudeCode && process.tool_call_id.as_deref() == Some(call_id) && process.is_running())
}

#[cfg(test)]
#[path = "external_events_tests.rs"]
mod external_events_tests;
