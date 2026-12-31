//! Session telemetry: what the ring in the header says and the panel behind it
//! (`TelemetryChip.tsx`, `TelemetryPanel.tsx`, `useSessionTelemetry.ts`).

mod chip;
mod panel;

use std::collections::HashMap;

use rune::{Tx, WakeKey};

use super::state::State;
use crate::model::model_label::split_effort;
use crate::model::telemetry::{self, CompactionSettings, ContextView, Usage, Watchdog};
use crate::model::types::{Role, TokenUsage};
use crate::model::wire::{Command, Event};
use crate::ui::kit::sheet::SheetState;

pub use chip::{chip, level_color};
pub use panel::{popover, sheet};

const TICK: WakeKey = WakeKey::new(0x7465_6c65_6d31_u64);

/// What the live connection said about one session since its page was last read.
#[derive(Default)]
struct Live {
    compaction: Option<CompactionSettings>,
    watchdog: Option<Watchdog>,
    steps: Vec<TokenUsage>,
    /// The prompt size after a compaction, and the latest counted message then.
    compacted: Option<(u64, Option<String>)>,
}

pub struct Telemetry {
    sessions: HashMap<String, Live>,
    /// The desktop popover.
    pub popover: bool,
    /// The phone's sheet.
    pub sheet: SheetState,
    next_tick: Option<f64>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            sessions: HashMap::new(),
            popover: false,
            sheet: SheetState::new(0x7465_6c65_6d32_u64),
            next_tick: None,
        }
    }
}

impl Telemetry {
    pub fn is_open(&self) -> bool {
        self.popover || self.sheet.is_open()
    }

    /// Whether the live connection said anything about this session.
    pub fn knows(&self, session_id: &str) -> bool {
        self.sessions.contains_key(session_id)
    }

    pub(in crate::ui) fn watchdog_for(&self, session_id: &str) -> Option<Watchdog> {
        self.sessions.get(session_id).and_then(|s| s.watchdog)
    }

    pub fn close(&mut self) {
        self.popover = false;
        self.sheet.close_now();
    }
}

/// Everything the ring and the panel show for the session in front.
pub struct Data {
    pub view: ContextView,
    pub usage: TokenUsage,
    pub compaction: Option<CompactionSettings>,
    pub watchdog: Option<Watchdog>,
    pub model: Option<String>,
    pub agent: String,
    pub path: Option<String>,
    pub created_at: String,
    pub running: bool,
    pub compacting: bool,
    pub turn_started_at_ms: Option<i64>,
    pub subagents_running: usize,
    pub subagents_total: usize,
    pub connected: bool,
}

fn counted_id(s: &State, session_id: &str) -> Option<String> {
    s.chats
        .get(session_id)?
        .transcript
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant && m.token_usage.is_some())
        .map(|m| m.id.clone())
}

pub fn data(s: &State, session_id: &str) -> Data {
    let chat = s.chats.get(session_id);
    let live = s.telemetry.sessions.get(session_id);
    let bot = s.bots.iter().find(|b| b.session_id == session_id);
    let session = s.overview.store.session(session_id);

    let mut usage = chat.map_or_else(Usage::default, |c| Usage::of(c.transcript.usage_messages()));
    for step in live.iter().flat_map(|l| &l.steps) {
        usage.add_step(step);
    }
    if let Some((tokens, seen)) = live.and_then(|l| l.compacted.as_ref())
        && live.is_some_and(|l| l.steps.is_empty())
        && *seen == counted_id(s, session_id)
    {
        usage.last_input = Some(*tokens);
    }

    let model = s.telemetry_model(session_id);
    let catalog = model.as_deref().and_then(|model| {
        let base = split_effort(model).0;
        s.models
            .iter()
            .find(|m| m.id == model || split_effort(&m.id).0 == base)?
            .context_window
    });
    let compaction = live.and_then(|l| l.compaction.clone());
    let view = telemetry::context_view(
        usage.last_input,
        usage.last_window.or(catalog),
        compaction.as_ref(),
    );

    let children: Vec<_> = s
        .overview
        .store
        .sessions()
        .data
        .into_iter()
        .flatten()
        .filter(|c| c.parent_session_id.as_deref() == Some(session_id))
        .collect();
    let background = chat.map_or(0, |c| c.background_subagents.len());
    let subagents_running = children
        .iter()
        .filter(|c| c.status == "running")
        .count()
        .max(background);

    Data {
        view,
        usage: usage.total,
        compaction,
        watchdog: live.and_then(|l| l.watchdog),
        model,
        agent: session.map(|x| x.agent.clone()).unwrap_or_default(),
        path: session.and_then(|x| x.working_dir.clone()),
        created_at: session.map(|x| x.created_at.clone()).unwrap_or_default(),
        running: s.running(session_id),
        compacting: bot.map_or_else(
            || session.is_some_and(|x| x.compacting && !x.summarizing),
            |b| b.compacting && !b.summarizing,
        ),
        turn_started_at_ms: chat.and_then(|c| c.turn_started_at_ms),
        subagents_running,
        subagents_total: children.len().max(subagents_running),
        connected: s.online,
    }
}

impl State {
    fn telemetry_model(&self, session_id: &str) -> Option<String> {
        self.session_model(session_id).or_else(|| {
            self.models
                .iter()
                .find(|m| m.is_default)
                .map(|m| m.id.clone())
        })
    }

    /// The ring's button: a sheet on a phone, a popover on a wide window.
    pub fn toggle_telemetry(&mut self) {
        if self.telemetry.is_open() {
            self.telemetry.close();
            return;
        }
        if self.drawer.window_width() < crate::ui::NARROW {
            self.overview.sheet.close_now();
            self.telemetry.sheet.open();
        } else {
            self.telemetry.popover = true;
        }
        self.refresh_telemetry_quota(false);
    }

    fn refresh_telemetry_quota(&mut self, force: bool) {
        let want = self
            .chat_id()
            .and_then(|id| self.telemetry_model(&id))
            .and_then(|model| super::overview::quota_want_for_model(&model, force));
        if let Some(want) = want {
            self.request(want);
        }
    }

    pub(super) fn telemetry_usage_updated(&mut self) {
        if self.telemetry.is_open() {
            self.refresh_telemetry_quota(false);
        }
    }

    /// Events were missed; the daemon says these again for the watched chat.
    pub(super) fn telemetry_reconnected(&mut self) {
        self.telemetry.sessions.clear();
        self.telemetry_usage_updated();
    }

    /// The latest page was read: it holds the steps counted so far.
    pub(super) fn telemetry_page_read(&mut self, session_id: &str) {
        if let Some(live) = self.telemetry.sessions.get_mut(session_id) {
            live.steps.clear();
        }
    }

    pub(super) fn telemetry_event(&mut self, event: &Event) {
        match event {
            Event::StepProgress {
                session_id,
                token_usage,
            } => {
                if self.chats.contains_key(session_id) {
                    let live = self
                        .telemetry
                        .sessions
                        .entry(session_id.clone())
                        .or_default();
                    live.compacted = None;
                    live.steps.push(*token_usage);
                }
            }
            Event::WatchdogStatus {
                session_id,
                enabled,
                available,
                frequency_seconds,
                running,
            } => {
                let live = self
                    .telemetry
                    .sessions
                    .entry(session_id.clone())
                    .or_default();
                live.watchdog = Some(Watchdog {
                    enabled: *enabled,
                    available: *available,
                    frequency_seconds: *frequency_seconds,
                    running: *running,
                });
            }
            Event::ProjectCompactionSettings {
                session_id,
                model,
                context_limit,
                session_model_context_window,
                custom_prompt,
                settings_valid,
            } => {
                let live = self
                    .telemetry
                    .sessions
                    .entry(session_id.clone())
                    .or_default();
                live.compaction = Some(CompactionSettings {
                    model: model.clone(),
                    context_limit: *context_limit,
                    session_model_context_window: *session_model_context_window,
                    custom_prompt: *custom_prompt,
                    settings_valid: *settings_valid,
                });
            }
            Event::CompactionCompleted {
                session_id,
                tokens_after: Some(tokens),
                ..
            } => {
                let seen = counted_id(self, session_id);
                let live = self
                    .telemetry
                    .sessions
                    .entry(session_id.clone())
                    .or_default();
                live.steps.clear();
                live.compacted = Some((*tokens, seen));
            }
            _ => {}
        }
    }

    pub fn telemetry_compact(&mut self) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        let model = self.session_model(&session_id);
        if let Some(link) = &self.link {
            link(Command::Compact { session_id, model });
        }
    }

    pub fn telemetry_watchdog(&mut self, enabled: bool) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if let Some(link) = &self.link {
            link(Command::SetWatchdogEnabled {
                session_id,
                enabled,
            });
        }
    }
}

/// Closes what a wider or narrower window has no place for, settles the sheet, and counts the
/// running turn's seconds while the panel is open.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let narrow = s.drawer.window_width() < crate::ui::NARROW;
    let mut dirty = false;
    if (!narrow && s.telemetry.sheet.is_mounted()) || (narrow && s.telemetry.popover) {
        s.telemetry.close();
        dirty = true;
    }
    dirty |= s.telemetry.sheet.poll(clock, tx);
    let ticking = s.telemetry.is_open() && s.chat_id().is_some_and(|id| s.running(&id));
    if !ticking {
        s.telemetry.next_tick = None;
        return dirty;
    }
    let due = s.telemetry.next_tick.is_some_and(|at| clock >= at);
    if due || s.telemetry.next_tick.is_none() {
        s.telemetry.next_tick = Some(clock + 1.0);
    }
    if let Some(at) = s.telemetry.next_tick {
        tx.wake_at_key(TICK, at);
    }
    dirty | due
}
