//! Records live events of a session's descendants (`session/childEventLog.ts`).
//!
//! A running child's transcript is only persisted when it finishes. Keeping the
//! descendant events routed to the active chat's subscription lets the read-only
//! child overlay show the child's live transcript even when opened mid-run.

use std::collections::{HashMap, HashSet, VecDeque};

use super::wire::Event;

/// Per-child cap; oldest events are dropped first.
pub const CHILD_EVENT_CAP: usize = 20_000;

/// Session an event belongs to for routing (`subagent_spawned` / `subagent_completed` route to
/// the parent, global events return `None`).
pub fn event_session_id(event: &Event) -> Option<&str> {
    match event {
        Event::SessionStatusChanged { session_id, .. }
        | Event::TurnCompleted { session_id }
        | Event::ThinkingDelta { session_id, .. }
        | Event::TokenDelta { session_id, .. }
        | Event::ToolStarted { session_id, .. }
        | Event::ToolCompleted { session_id, .. }
        | Event::ProviderRetry { session_id, .. }
        | Event::StepProgress { session_id, .. }
        | Event::QuestionRequested { session_id, .. }
        | Event::SessionModelChanged { session_id, .. }
        | Event::SessionAttentionChanged { session_id }
        | Event::SessionHistoryChanged { session_id }
        | Event::SessionMigrationStarted { session_id, .. }
        | Event::SessionMigrationFinished { session_id }
        | Event::SessionSummaryProgress { session_id, .. }
        | Event::UtilityRetry { session_id, .. }
        | Event::UtilityQueued { session_id, .. }
        | Event::CompactionStarted { session_id }
        | Event::CompactionCompleted { session_id, .. }
        | Event::ProcessStarted { session_id, .. }
        | Event::ProcessFinished { session_id, .. }
        | Event::ProcessOutput { session_id, .. } => Some(session_id.as_str()),
        Event::ErrorOccurred { session_id, .. } => session_id.as_deref(),
        Event::SubagentSpawned {
            parent_session_id, ..
        }
        | Event::SubagentCompleted {
            parent_session_id, ..
        } => Some(parent_session_id.as_str()),
        _ => None,
    }
}

pub struct ChildEventLog {
    root_session_id: String,
    cap: usize,
    events: HashMap<String, VecDeque<(u64, Event)>>,
    cursor: u64,
    descendants: HashSet<String>,
    other_watched: Option<String>,
    /// A watch can start delivering transcript deltas before REST supplies their parent.
    /// Keep a bounded staging queue until a spawn or a known link establishes ancestry.
    unclassified: VecDeque<(String, u64, Event)>,
}

impl Default for ChildEventLog {
    fn default() -> Self {
        Self::new(String::new(), CHILD_EVENT_CAP)
    }
}

impl ChildEventLog {
    pub fn new(root_session_id: String, cap: usize) -> Self {
        Self {
            root_session_id,
            cap: cap.max(1),
            events: HashMap::new(),
            cursor: 0,
            descendants: HashSet::new(),
            other_watched: None,
            unclassified: VecDeque::new(),
        }
    }

    pub fn root_session_id(&self) -> &str {
        &self.root_session_id
    }

    pub fn reset_for(&mut self, root_session_id: &str) {
        if self.root_session_id != root_session_id {
            self.root_session_id = root_session_id.to_owned();
            self.events.clear();
            self.descendants.clear();
            self.other_watched = None;
            self.unclassified.clear();
        }
    }

    pub fn clear(&mut self) {
        self.root_session_id.clear();
        self.events.clear();
        self.descendants.clear();
        self.other_watched = None;
        self.unclassified.clear();
    }

    pub fn set_other_watched(&mut self, session: Option<&str>) {
        self.other_watched = session.map(str::to_owned);
        if let Some(session) = session {
            self.unclassified.retain(|(id, _, _)| id != session);
        }
    }

    pub fn knows(&self, session_id: &str) -> bool {
        self.descendants.contains(session_id)
    }

    pub fn register(&mut self, parent: &str, child: &str) -> bool {
        if self.root_session_id.is_empty()
            || (parent != self.root_session_id && !self.knows(parent))
        {
            return false;
        }
        if self.knows(child) {
            return false;
        }
        let mut discovered = vec![child.to_owned()];
        let mut registered = false;
        while let Some(id) = discovered.pop() {
            if id == self.root_session_id
                || self.other_watched.as_deref() == Some(&id)
                || !self.descendants.insert(id.clone())
            {
                continue;
            }
            registered = true;
            let events = &mut self.events;
            self.unclassified.retain(|(session, seq, event)| {
                if session != &id {
                    return true;
                }
                if let Event::SubagentSpawned {
                    child_session_id, ..
                }
                | Event::SubagentCompleted {
                    child_session_id, ..
                } = event
                {
                    discovered.push(child_session_id.clone());
                }
                let queue = events.entry(id.clone()).or_default();
                push_bounded(queue, (*seq, event.clone()), self.cap);
                false
            });
        }
        registered
    }

    pub fn record(&mut self, event: &Event) {
        if self.root_session_id.is_empty() {
            return;
        }
        if let Event::SubagentSpawned {
            parent_session_id,
            child_session_id,
            ..
        }
        | Event::SubagentCompleted {
            parent_session_id,
            child_session_id,
            ..
        } = event
        {
            self.register(parent_session_id, child_session_id);
        }
        let Some(session_id) = event_session_id(event) else {
            return;
        };
        if session_id == self.root_session_id || self.other_watched.as_deref() == Some(session_id) {
            return;
        }
        if self.knows(session_id) {
            self.cursor += 1;
            let queue = self.events.entry(session_id.to_owned()).or_default();
            push_bounded(queue, (self.cursor, event.clone()), self.cap);
        } else if matches!(
            event,
            Event::TokenDelta { .. }
                | Event::ThinkingDelta { .. }
                | Event::ToolStarted { .. }
                | Event::ToolCompleted { .. }
                | Event::ProviderRetry { .. }
                | Event::SubagentSpawned { .. }
                | Event::SubagentCompleted { .. }
        ) {
            // These are routed by the watch. Global status broadcasts never enter staging.
            self.cursor += 1;
            push_bounded(
                &mut self.unclassified,
                (session_id.to_owned(), self.cursor, event.clone()),
                self.cap,
            );
        }
    }

    pub fn events_for(&self, session_id: &str) -> Vec<Event> {
        self.events_since(session_id, 0).cloned().collect()
    }

    pub fn discard_events(&mut self, session_id: &str) {
        self.events.remove(session_id);
    }

    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    pub fn events_since(&self, session_id: &str, cursor: u64) -> impl Iterator<Item = &Event> {
        self.events
            .get(session_id)
            .into_iter()
            .flatten()
            .filter(move |(seq, _)| *seq > cursor)
            .map(|(_, event)| event)
    }
}

fn push_bounded<T>(queue: &mut VecDeque<T>, value: T, cap: usize) {
    if queue.len() == cap {
        queue.pop_front();
    }
    queue.push_back(value);
}
