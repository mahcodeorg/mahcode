//! Per-chat loaded state, row building, and running-state helpers.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::{PendingPermission, PendingQuestion, QuestionDraft, Switch};
use crate::model::outbox::{Outbox, Outgoing, SendState};
use crate::model::overview::store::Store;
use crate::model::rail::{self, RailTurn};
use crate::model::rows::{self, Delivery, Row};
use crate::model::steps::Steps;
use crate::model::transcript::Transcript;
use crate::model::types::{AccessRequest, Bot};
use crate::model::wire::WaitingMessage;
use crate::ui::time;

/// One chat as far as it is loaded.
pub struct Chat {
    pub transcript: Transcript,
    pub rows: Vec<Row>,
    /// Turn-start entries matching `rows`, rebuilt only in `Chat::rebuild`.
    pub rail: Vec<RailTurn>,
    pub loaded: bool,
    pub loading: bool,
    /// Something changed while the latest page was being read: read it once more.
    pub stale: bool,
    pub error: Option<String>,
    /// Bumped whenever rows are inserted or replaced, so the list rereads their keys.
    pub revision: u64,
    /// Turns the person opened.
    pub open_turns: HashSet<String>,
    pub access: Vec<AccessRequest>,
    /// The daemon's list of messages the running turn has not taken.
    pub waiting: Vec<WaitingMessage>,
    pub question: Option<PendingQuestion>,
    pub question_draft: Option<QuestionDraft>,
    pub permissions: Vec<PendingPermission>,
    /// Suppress fallback attention until a list read started after this answer.
    attention_answered: Option<Instant>,
    attention_observed: Option<(Instant, bool)>,
    prompt_changed: Option<Instant>,
    prompt_removed: Option<Instant>,
    /// What a failed model request says while it waits to be repeated.
    pub retrying: Option<String>,
    /// The last error the turn ended with.
    pub failure: Option<String>,
    /// Words a summary has produced so far.
    pub summary_words: u64,
    /// Structured summary progress (stage, words, retry, queued) from live events.
    pub summary_progress: crate::model::compaction::SummaryProgress,
    /// When the running summary/compaction started (epoch ms), if known.
    pub summary_started_at_ms: Option<i64>,
    /// The daemon's words for the summary of a model switch.
    pub summary_headline: Option<String>,
    /// The session record was asked for, for those words and the clock.
    pub(in crate::ui) summary_asked: bool,
    /// Not before this: the last read failed.
    pub(in crate::ui) summary_retry_at: f64,
    /// Live activity phase for the status line at the end of the transcript.
    pub phase: Option<crate::model::activity::StreamPhase>,
    /// Timestamp (epoch ms) of the last stream event in this chat.
    pub last_event_at_ms: Option<i64>,
    /// Timestamp (epoch ms) when the current turn started running.
    pub turn_started_at_ms: Option<i64>,
    /// Active running tool calls tracked for O(1) `derive_activity` without scanning rows.
    pub running_tools: Vec<crate::model::activity::RunningTool>,
    /// Running background subagent sessions reported via `subagent_spawned` / `subagent_completed`.
    pub(in crate::ui) subagents_dirty: bool,
    subagents_running_context: bool,
    pub background_subagents: Vec<crate::model::activity::BackgroundSubagent>,
    subagent_order: Vec<String>,
    /// Live subagent child states keyed by `child_session_id`.
    pub subagents: HashMap<String, crate::model::subagent::ChildLink>,
    /// Mapping from parent tool `call_id` to `child_session_id` (from `subagent_spawned`).
    pub subagent_calls: HashMap<String, String>,
    /// Resolved subagent links keyed by `call_id`, rebuilt in `Chat::rebuild`.
    pub resolved_subagents: HashMap<String, crate::model::subagent::SubagentCall>,
    /// Running background processes reported via `process_started` / `process_finished`.
    pub background_processes: Vec<crate::model::activity::BackgroundProcess>,
    /// All known background processes and their latest live output tails.
    pub processes: crate::model::processes::Processes,
    /// When the in-flight `GET /api/sessions/{id}/processes` request started (minus clock margin).
    pub processes_requested_at_ms: Option<i64>,
    /// Status and exit code for every known process (running or finished), keyed by `tool_call_id`.
    pub process_by_call: HashMap<String, (String, Option<i64>)>,
    /// True while a `GET /api/sessions/{id}/processes` request is in flight for this chat.
    pub loading_processes: bool,
    /// A `process_started`/`process_finished` event arrived while loading processes; refetch once.
    pub processes_stale: bool,
    /// Provider retry state for `derive_activity`.
    pub activity_retry: Option<(u32, u32, u64, String, i64)>,
    /// Call/process IDs for which the expandable details drawer was opened (`openFor`).
    pub activity_details_open_for: Vec<String>,
    /// Message id whose streamed thinking/content lengths are tracked below.
    pub streaming_message_id: Option<String>,
    /// Which step is arriving and how long the seen ones took.
    pub steps: Steps,
    /// Byte/char length of the current step's streamed thinking text.
    pub streaming_thinking_len: usize,
    /// Byte/char length of the current step's streamed content text.
    pub streaming_content_len: usize,
    pub git: Option<crate::model::git::GitStatus>,
    /// The question a model switch puts before a message.
    pub switch: Option<Switch>,
    /// Stop was pressed and the daemon has not said it stopped yet.
    pub stopping: bool,
    /// The view shows the end of the chat.
    pub at_bottom: bool,
    /// Where the view was scrolled to when it last said, to tell which way it went.
    pub scrolled_to: f32,
    /// Something arrived while the view was scrolled up.
    pub unseen: bool,
    /// The daemon was working on the last turn when the rows were built.
    pub(in crate::ui) running: bool,
    /// Last visible row range reported by Rune's virtual list (used to order diff prefetch).
    pub visible_rows: Option<std::ops::Range<usize>>,
    /// Row keys currently playing a one-shot entrance animation, mapped to their settle deadline
    /// (`None` until the first `poll` after insertion). Cleared after settling for zero overhead.
    pub entering: HashMap<String, Option<f64>>,
    /// A message sent from here is confirmed and its turn's status has not arrived: the activity
    /// line, and nothing else, keeps saying "Working". Holds the limit (`None` until the first
    /// `poll`).
    pub awaiting_status: Option<Option<f64>>,
}

impl Default for Chat {
    fn default() -> Chat {
        Chat {
            transcript: Transcript::default(),
            rows: Vec::new(),
            rail: Vec::new(),
            loaded: false,
            loading: false,
            stale: false,
            error: None,
            revision: 0,
            open_turns: HashSet::new(),
            access: Vec::new(),
            waiting: Vec::new(),
            question: None,
            question_draft: None,
            permissions: Vec::new(),
            attention_answered: None,
            attention_observed: None,
            prompt_changed: None,
            prompt_removed: None,
            retrying: None,
            failure: None,
            summary_words: 0,
            summary_progress: crate::model::compaction::SummaryProgress::default(),
            summary_started_at_ms: None,
            summary_headline: None,
            summary_asked: false,
            summary_retry_at: 0.0,
            phase: None,
            last_event_at_ms: None,
            turn_started_at_ms: None,
            running_tools: Vec::new(),
            subagents_dirty: true,
            subagents_running_context: false,
            background_subagents: Vec::new(),
            subagent_order: Vec::new(),
            subagents: HashMap::new(),
            subagent_calls: HashMap::new(),
            resolved_subagents: HashMap::new(),
            background_processes: Vec::new(),
            processes: crate::model::processes::Processes::default(),
            processes_requested_at_ms: None,
            process_by_call: HashMap::new(),
            loading_processes: false,
            processes_stale: false,
            activity_retry: None,
            activity_details_open_for: Vec::new(),
            streaming_message_id: None,
            steps: Steps::default(),
            streaming_thinking_len: 0,
            streaming_content_len: 0,
            git: None,
            switch: None,
            stopping: false,
            at_bottom: true,
            scrolled_to: 0.0,
            unseen: false,
            running: false,
            visible_rows: None,
            entering: HashMap::new(),
            awaiting_status: None,
        }
    }
}

impl Chat {
    pub(in crate::ui) fn prompt_changed(&mut self, removed: bool) {
        let now = Instant::now();
        self.prompt_changed = Some(now);
        if removed {
            self.prompt_removed = Some(now);
        }
    }

    pub(in crate::ui) fn clear_question(&mut self) {
        if self.question.take().is_some() {
            self.prompt_changed(true);
        }
        self.question_draft = None;
    }

    pub(in crate::ui) fn prompt_blocked(&self, deny: bool) -> bool {
        let since = if deny {
            self.prompt_removed
        } else {
            self.prompt_changed
        };
        since.is_some_and(|at| at.elapsed() < Duration::from_millis(500))
    }

    pub(in crate::ui) fn suppress_attention(&mut self) {
        self.attention_answered = Some(Instant::now());
        self.attention_observed = None;
    }

    pub(in crate::ui) fn observe_attention(&mut self, started: Instant, has_attention: bool) {
        if self
            .attention_answered
            .is_some_and(|answered| started > answered)
            && self
                .attention_observed
                .is_none_or(|(seen, _)| started > seen)
        {
            self.attention_observed = Some((started, has_attention));
        }
    }

    pub(in crate::ui) fn fallback_attention(&self, listed: bool) -> bool {
        if self.attention_answered.is_none() {
            return listed;
        }
        self.attention_observed
            .is_some_and(|(_, has_attention)| has_attention)
    }

    /// Marks a row key to play the one-shot entrance animation when next rendered.
    /// Ignored before the chat's initial history has loaded or if already animating.
    pub fn mark_entering(&mut self, key: &str) {
        if self.loaded && !self.entering.contains_key(key) {
            self.entering.insert(key.to_owned(), None);
        }
    }

    /// Returns `true` if `key` is currently playing its one-shot entrance animation.
    pub fn is_entering(&self, key: &str) -> bool {
        self.entering.contains_key(key)
    }

    /// Records a process's status for its starting tool call; a finished process never
    /// reverts to `"running"`. Bumps `revision` when the entry changes so virtualized rows redraw.
    pub fn record_process(
        &mut self,
        tool_call_id: Option<&str>,
        status: &str,
        exit_code: Option<i64>,
    ) {
        let Some(call_id) = tool_call_id.filter(|id| !id.is_empty()) else {
            return;
        };
        if let Some((prev_status, _)) = self.process_by_call.get(call_id)
            && prev_status != "running"
            && status == "running"
        {
            return;
        }
        let next = (status.to_owned(), exit_code);
        if self.process_by_call.get(call_id) != Some(&next) {
            self.process_by_call.insert(call_id.to_owned(), next);
            self.revision += 1;
        }
    }

    /// Takes a snapshot of a running summary: never fewer words or an earlier stage, and the
    /// known start time stays unless the snapshot's differs by more than 2 seconds.
    pub(in crate::ui) fn merge_summary(
        &mut self,
        snapshot: &crate::model::compaction::SummaryProgressSnapshot,
        elapsed_ms: Option<i64>,
    ) {
        self.summary_progress.merge_snapshot(snapshot);
        self.summary_words = self.summary_progress.words;
        if let Some(ms) = elapsed_ms {
            let started = chrono::Utc::now().timestamp_millis() - ms.max(0);
            match self.summary_started_at_ms {
                Some(known) if (known - started).abs() <= 2_000 => {}
                _ => self.summary_started_at_ms = Some(started),
            }
        }
    }

    pub(in crate::ui) fn rebuild(
        &mut self,
        session_id: &str,
        bots: &[Bot],
        outbox: &Outbox,
        store: &Store,
    ) {
        self.running = is_running(session_id, bots, outbox, store);
        self.rebuild_rows(session_id, bots, outbox, store);
    }

    /// Rebuild with the running state already determined by the read-only overlay.
    pub(in crate::ui) fn rebuild_rows(
        &mut self,
        session_id: &str,
        bots: &[Bot],
        outbox: &Outbox,
        store: &Store,
    ) {
        let mut delivery = HashMap::new();
        let mut waiting = Vec::new();
        let mut pending = 0;
        let held = self.transcript.messages.len();
        for m in outbox.of(session_id) {
            if self.transcript.contains(&m.id) {
                continue;
            }
            let state = match &m.state {
                SendState::Sending => Delivery::Sending,
                SendState::Held => Delivery::Held,
                SendState::Steering => Delivery::Waiting {
                    can_force: false,
                    forcing: false,
                    held: false,
                },
                SendState::Queued => Delivery::Queued,
                SendState::Failed(why) => Delivery::Failed(why.clone()),
            };
            delivery.insert(m.id.clone(), state);
            if m.steer || matches!(m.state, SendState::Queued | SendState::Steering) {
                waiting.push(m.message());
            } else {
                self.transcript.messages.push(m.message());
                pending += 1;
            }
        }
        for entry in &self.waiting {
            if self.transcript.contains(&entry.id) {
                continue;
            }
            let failed = matches!(delivery.get(&entry.id), Some(Delivery::Failed(_)));
            if !failed {
                delivery.insert(
                    entry.id.clone(),
                    Delivery::Waiting {
                        can_force: entry.can_force,
                        forcing: entry.forcing,
                        held: entry.held(),
                    },
                );
            }
            if !waiting.iter().any(|m| m.id == entry.id) {
                waiting.push(Outgoing::waiting_message(entry));
            }
        }
        let context = rows::Context {
            bots,
            session_id,
            running: self.running,
            open: &self.open_turns,
            access: &self.access,
            delivery: &delivery,
            waiting: &waiting,
            steps: &self.steps,
        };
        self.rows = rows::rows(&self.transcript.messages, &context, time::day_key);
        self.rail = rail::turns(&self.rows);
        if self.subagents_dirty
            || (!self.resolved_subagents.is_empty()
                && self.subagents_running_context != self.running)
        {
            self.refresh_subagents(store);
        }
        debug_assert_eq!(self.transcript.messages.len(), held + pending);
        self.transcript.messages.truncate(held);
        self.revision += 1;
    }

    /// Recomputes `resolved_subagents` from the transcript, live child events, and session store.
    /// Returns `true` if any resolved subagent changed.
    pub(in crate::ui) fn refresh_subagents(&mut self, store: &Store) -> bool {
        self.subagents_dirty = false;
        self.subagents_running_context = self.running;
        let reports = crate::model::subagent::completed_reports(&self.transcript.messages);
        let mut resolved = HashMap::new();
        let mut order = Vec::new();
        for call in self.transcript.messages.iter().flat_map(|m| &m.tool_calls) {
            if crate::model::tool_label::is_subagent_tool_name(&call.tool_name) {
                let link = crate::model::subagent::resolve_call(
                    call,
                    &reports,
                    &self.subagents,
                    &self.subagent_calls,
                    &|id| store.session(id).map(|s| s.status.as_str()),
                    self.running,
                );
                if resolved.insert(call.id.clone(), link).is_none() {
                    order.push(call.id.clone());
                }
            }
        }
        let changed = resolved != self.resolved_subagents || order != self.subagent_order;
        self.resolved_subagents = resolved;
        self.subagent_order = order;
        let background = self.running_children();
        let changed = changed || background != self.background_subagents;
        self.background_subagents = background;
        changed
    }

    /// Running children for the activity line: those of the calls in the transcript, then
    /// those the daemon has announced whose call is not in it (yet).
    fn running_children(&self) -> Vec<crate::model::activity::BackgroundSubagent> {
        use crate::model::activity::BackgroundSubagent;
        use crate::model::subagent::ChildStatus;
        let mut running: Vec<_> = self
            .ordered_subagents()
            .filter(|s| s.status == ChildStatus::Running)
            .map(|s| BackgroundSubagent {
                child_session_id: s.session_id.clone().unwrap_or_else(|| s.call_id.clone()),
                agent: s.agent.clone(),
                started_at_ms: s.started_at_ms,
            })
            .collect();
        let mut unattached: Vec<_> = self
            .subagents
            .values()
            .filter(|link| link.status == ChildStatus::Running)
            .filter(|link| {
                !self
                    .resolved_subagents
                    .values()
                    .any(|call| call.session_id.as_deref() == Some(link.session_id.as_str()))
            })
            .map(|link| BackgroundSubagent {
                child_session_id: link.session_id.clone(),
                agent: link.agent.clone().unwrap_or_default(),
                started_at_ms: link.started_at_ms,
            })
            .collect();
        unattached.sort_by(|a, b| {
            (a.started_at_ms, &a.child_session_id).cmp(&(b.started_at_ms, &b.child_session_id))
        });
        running.extend(unattached);
        running
    }

    pub(in crate::ui) fn ordered_subagents(
        &self,
    ) -> impl Iterator<Item = &crate::model::subagent::SubagentCall> {
        self.subagent_order
            .iter()
            .filter_map(|id| self.resolved_subagents.get(id))
    }
}

/// A turn is under way: the daemon says so, or a message that starts one is on its way.
/// The bots list speaks for a bot's own chat, the overview for a session a bot manages.
pub(in crate::ui::state) fn is_running(
    session_id: &str,
    bots: &[Bot],
    outbox: &Outbox,
    store: &Store,
) -> bool {
    let daemon = match bots.iter().find(|b| b.session_id == session_id) {
        Some(bot) => bot.running(),
        None => store.session(session_id).is_some_and(|s| s.running()),
    };
    daemon
        || outbox
            .of(session_id)
            .any(|m| !m.steer && m.state == SendState::Sending)
}
