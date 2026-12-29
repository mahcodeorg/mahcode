//! State and event/snapshot lifecycle for the Live compaction dialog.

use crate::model::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, apply_compaction_event, merge_live_snapshot,
};
use crate::model::context::ContextReply;
use crate::model::wire::Event;
use crate::ui::State;

/// Active tab of the Live compaction dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CompactionTab {
    #[default]
    Live,
    Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CopyState {
    #[default]
    Idle,
    Copied,
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct ElapsedAnchor {
    pub started_at_ms: i64,
    pub seq: u64,
    pub received_at_ms: i64,
    pub elapsed_ms: i64,
}

/// Everything belonging to one open Live compaction window. Created fresh on open, dropped on
/// close, and stamped with a monotonic generation so late answers never leak across sessions.
pub struct CompactionLiveSession {
    pub generation: u64,
    pub session_id: String,
    pub live: Option<CompactionLiveSnapshot>,
    pub loading: bool,
    pub error: Option<String>,
    pub fetched: bool,
    pub buffered: Vec<Event>,
    pub tab: CompactionTab,
    pub thinking_open: bool,
    pub thinking_touched: bool,
    pub prev_open: bool,
    pub copy_state: CopyState,
    pub copy_clear_at: Option<f64>,
    pub thinking_at_bottom: bool,
    pub output_at_bottom: bool,
    pub anchor: Option<ElapsedAnchor>,
    pub next_poll_at: f64,
}

impl CompactionLiveSession {
    pub fn new(generation: u64, session_id: String) -> Self {
        Self {
            generation,
            session_id,
            live: None,
            loading: true,
            error: None,
            fetched: false,
            buffered: Vec::new(),
            tab: CompactionTab::Live,
            thinking_open: false,
            thinking_touched: false,
            prev_open: false,
            copy_state: CopyState::Idle,
            copy_clear_at: None,
            thinking_at_bottom: true,
            output_at_bottom: true,
            anchor: None,
            next_poll_at: 0.0,
        }
    }

    pub fn record_anchor(&mut self, snap: Option<&CompactionLiveSnapshot>, now_ms: i64) {
        let Some(snap) = snap else {
            return;
        };
        let seq = snap.seq.unwrap_or(0);
        let replace = match self.anchor {
            None => true,
            Some(cur) => {
                snap.started_at_ms > cur.started_at_ms
                    || (snap.started_at_ms == cur.started_at_ms && seq >= cur.seq)
            }
        };
        if replace {
            self.anchor = Some(ElapsedAnchor {
                started_at_ms: snap.started_at_ms,
                seq,
                received_at_ms: now_ms,
                elapsed_ms: snap.elapsed_ms,
            });
        }
    }

    pub fn elapsed_ms(&self, now_ms: i64) -> i64 {
        let Some(live) = &self.live else {
            return 0;
        };
        if live.active
            && let Some(anchor) = self.anchor
            && anchor.started_at_ms == live.started_at_ms
        {
            return anchor.elapsed_ms + (now_ms - anchor.received_at_ms).max(0);
        }
        live.elapsed_ms.max(0)
    }

    pub fn apply_snapshot(&mut self, incoming: Option<CompactionLiveSnapshot>, now_ms: i64) {
        self.record_anchor(incoming.as_ref(), now_ms);
        if !self.fetched {
            let mut next = incoming;
            let buffered = std::mem::take(&mut self.buffered);
            if let Some(snap) = &next
                && snap.active
                && !buffered.is_empty()
            {
                let server_empty = snap.output_chars == 0 && snap.thinking_chars == 0;
                for ev in &buffered {
                    if matches!(ev, Event::SessionSummaryProgress { .. }) && !server_empty {
                        continue;
                    }
                    next = apply_compaction_event(next, ev, &self.session_id);
                }
            }
            self.fetched = true;
            self.loading = false;
            self.error = None;
            self.live = next;
        } else {
            self.live = merge_live_snapshot(self.live.take(), incoming);
        }
        if !self.thinking_touched
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.stage == CompactionLiveStage::Thinking)
        {
            self.thinking_open = true;
        }
    }

    pub fn apply_event(&mut self, event: &Event) -> bool {
        if !crate::model::compaction::is_compaction_event(event, &self.session_id) {
            return false;
        }
        if !self.fetched {
            self.buffered.push(event.clone());
            return false;
        }
        self.live = apply_compaction_event(self.live.take(), event, &self.session_id);
        if !self.thinking_touched
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.stage == CompactionLiveStage::Thinking)
        {
            self.thinking_open = true;
        }
        matches!(
            event,
            Event::UtilityRetry {
                discard_preview: true,
                ..
            }
        )
    }
}

impl State {
    pub fn open_compaction_live(&mut self, session_id: &str) {
        self.open_compaction_live_from(session_id, None);
    }

    pub fn open_compaction_live_from(&mut self, session_id: &str, opener: Option<&str>) {
        let generation = self.overview.next_context_gen();
        self.overview.compaction_opener = opener.map(str::to_owned);
        self.overview.compaction_live = Some(CompactionLiveSession::new(
            generation,
            session_id.to_owned(),
        ));
        self.overview.send_context(
            generation,
            crate::model::context::ContextCommand::FetchCompactionLive {
                session_id: session_id.to_owned(),
            },
        );
    }

    pub fn close_compaction_live(&mut self) {
        self.overview.compaction_live = None;
        self.overview.compaction_opener = None;
    }

    pub fn close_compaction_live_tx(&mut self, tx: &mut rune::Tx) {
        let opener = self.overview.compaction_opener.take();
        let compacting = self
            .overview
            .compaction_live
            .as_ref()
            .and_then(|ses| self.bots.iter().find(|b| b.session_id == ses.session_id))
            .is_some_and(|b| b.compacting && !b.summarizing);
        self.overview.compaction_live = None;
        let target = match opener.as_deref() {
            Some("compact-now") => "compact-now",
            Some(key @ ("activity-compaction" | "overview-compaction-card")) if compacting => key,
            Some(key) if compacting => key,
            _ => "draft",
        };
        tx.focus(target, target != "draft");
    }

    pub fn refresh_compaction_live(&mut self) {
        let Some(ses) = &self.overview.compaction_live else {
            return;
        };
        let (generation, sid) = (ses.generation, ses.session_id.clone());
        self.overview.send_context(
            generation,
            crate::model::context::ContextCommand::FetchCompactionLive { session_id: sid },
        );
    }

    pub(in crate::ui) fn apply_compaction_live_reply(
        &mut self,
        generation: u64,
        reply: ContextReply,
    ) {
        let ContextReply::CompactionLive { session_id, result } = reply else {
            return;
        };
        let Some(ses) = self.overview.compaction_live.as_mut() else {
            return;
        };
        if ses.generation != generation || ses.session_id != session_id {
            return;
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        match result {
            Ok(snap) => {
                let was_first = !ses.fetched;
                let has_delta = ses
                    .buffered
                    .iter()
                    .any(|e| matches!(e, Event::SessionSummaryProgress { .. }));
                ses.apply_snapshot(snap, now_ms);
                if was_first
                    && has_delta
                    && ses
                        .live
                        .as_ref()
                        .is_some_and(|l| l.active && (l.output_chars > 0 || l.thinking_chars > 0))
                {
                    self.refresh_compaction_live();
                }
            }
            Err(err) => {
                if !ses.fetched {
                    ses.fetched = true;
                    ses.loading = false;
                    ses.buffered.clear();
                    ses.error = Some(err);
                }
            }
        }
    }

    pub(in crate::ui) fn forward_compaction_event(&mut self, event: &Event) {
        let should_refresh = match self.overview.compaction_live.as_mut() {
            Some(ses) => ses.apply_event(event),
            None => false,
        };
        if should_refresh {
            self.refresh_compaction_live();
        }
    }

    /// Time-based ticks for copy confirmation timeout and attempt > 1 quality-retry polling.
    pub(in crate::ui) fn poll_compaction_live(&mut self, clock: f64) -> bool {
        let Some(ses) = self.overview.compaction_live.as_mut() else {
            return false;
        };
        let mut changed = false;
        if let Some(due) = ses.copy_clear_at
            && clock >= due
        {
            ses.copy_clear_at = None;
            ses.copy_state = CopyState::Idle;
            changed = true;
        }
        let needs_poll = ses.live.as_ref().is_some_and(|l| l.active && l.attempt > 1);
        if needs_poll && clock >= ses.next_poll_at {
            ses.next_poll_at = clock + 0.75;
            self.refresh_compaction_live();
        }
        changed
    }
}
