//! State and event/snapshot lifecycle for the Live compaction dialog.

use std::rc::Rc;

use rune::{Tx, WakeKey};

use crate::model::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, apply_compaction_event, merge_live_snapshot,
};
use crate::model::context::ContextReply;
use crate::model::wire::Event;
use crate::ui::State;

/// Wake-up key for clearing the "Copied" / "Copy failed" label after 1.8 s.
pub const COMPACTION_COPY_WAKE: WakeKey = WakeKey::new(0x636d_7063_6f70_u64);
/// Wake-up key for the 750 ms quality-retry polling timer (attempt > 1).
pub const COMPACTION_POLL_WAKE: WakeKey = WakeKey::new(0x636d_7070_6f6c_u64);
/// Target chunk size when splitting long summaries so streaming deltas only re-shape the tail.
const OUTPUT_CHUNK_BYTES: usize = 4096;

/// Splits `text` into chunks ONLY after a `\n`, once the current chunk already holds at least
/// `OUTPUT_CHUNK_BYTES` bytes. The `\n` separating two chunks is omitted so `chunks.join("\n") == text`.
pub fn split_output_chunks(text: &str) -> Vec<Rc<str>> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    append_output_chunks(&mut chunks, text);
    chunks
}

pub fn append_output_chunks(chunks: &mut Vec<Rc<str>>, added: &str) {
    if added.is_empty() {
        return;
    }
    let cur = match chunks.pop() {
        Some(last) => {
            let mut s = String::with_capacity(last.len() + added.len());
            s.push_str(&last);
            s.push_str(added);
            s
        }
        None => added.to_owned(),
    };
    let mut start = 0usize;
    let bytes = cur.as_bytes();
    while bytes.len() - start >= OUTPUT_CHUNK_BYTES {
        let Some(rel_nl) = bytes[start + OUTPUT_CHUNK_BYTES..]
            .iter()
            .position(|&b| b == b'\n')
        else {
            break;
        };
        let nl = start + OUTPUT_CHUNK_BYTES + rel_nl;
        chunks.push(Rc::from(&cur[start..nl]));
        start = nl + 1;
    }
    chunks.push(Rc::from(&cur[start..]));
}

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
    pub tab_change_seq: u64,
    pub thinking_open: bool,
    pub thinking_touched: bool,
    pub prev_open: bool,
    pub copy_state: CopyState,
    pub copy_clear_at: Option<f64>,
    pub thinking_at_bottom: bool,
    pub output_at_bottom: bool,
    pub anchor: Option<ElapsedAnchor>,
    pub next_poll_at: f64,
    /// True while a `FetchCompactionLive` refresh request is in flight.
    pub refresh_in_flight: bool,
    /// Shared text buffers so drawing never clones up to 128 KB per frame.
    pub thinking_rc: Rc<str>,
    pub output_rc: Rc<str>,
    /// Chunked view of `output_rc` so incremental streaming only re-shapes the trailing chunk.
    pub output_chunks: Vec<Rc<str>>,
    pub prev_checkpoint_rc: Rc<str>,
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
            tab_change_seq: 0,
            thinking_open: false,
            thinking_touched: false,
            prev_open: false,
            copy_state: CopyState::Idle,
            copy_clear_at: None,
            thinking_at_bottom: true,
            output_at_bottom: true,
            anchor: None,
            next_poll_at: 0.0,
            refresh_in_flight: false,
            thinking_rc: Rc::from(""),
            output_rc: Rc::from(""),
            output_chunks: Vec::new(),
            prev_checkpoint_rc: Rc::from(""),
        }
    }

    pub fn sync_text_caches(&mut self) {
        let Some(live) = &self.live else {
            if !self.thinking_rc.is_empty() {
                self.thinking_rc = Rc::from("");
            }
            if !self.output_rc.is_empty() {
                self.output_rc = Rc::from("");
                self.output_chunks.clear();
            }
            if !self.prev_checkpoint_rc.is_empty() {
                self.prev_checkpoint_rc = Rc::from("");
            }
            return;
        };
        if self.thinking_rc.as_ref() != live.thinking_text.as_str() {
            self.thinking_rc = Rc::from(live.thinking_text.as_str());
        }
        if self.output_rc.as_ref() != live.output_text.as_str() {
            let text = live.output_text.as_str();
            let can_append = !self.output_chunks.is_empty()
                && text.len() >= self.output_rc.len()
                && text.starts_with(self.output_rc.as_ref());
            if can_append {
                let added = &text[self.output_rc.len()..];
                self.output_rc = Rc::from(text);
                append_output_chunks(&mut self.output_chunks, added);
            } else {
                self.output_rc = Rc::from(text);
                self.output_chunks = split_output_chunks(text);
            }
        }
        let prev_text = live
            .input
            .as_ref()
            .and_then(|i| i.previous_checkpoint_preview.as_deref())
            .unwrap_or("");
        if self.prev_checkpoint_rc.as_ref() != prev_text {
            self.prev_checkpoint_rc = Rc::from(prev_text);
        }
    }

    pub fn set_tab(&mut self, tab: CompactionTab) {
        if self.tab != tab {
            self.tab = tab;
            self.tab_change_seq = self.tab_change_seq.wrapping_add(1);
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
            self.error = None;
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
        self.sync_text_caches();
    }

    pub fn apply_event(&mut self, event: &Event) -> bool {
        if !crate::model::compaction::is_compaction_event(event, &self.session_id) {
            return false;
        }
        if !self.fetched {
            self.buffered.push(event.clone());
            return false;
        }
        let prev_len = self.live.as_ref().map_or(0, |l| l.output_text.len());
        let was_truncated = self.live.as_ref().is_some_and(|l| l.output_truncated);
        self.live = apply_compaction_event(self.live.take(), event, &self.session_id);
        if !self.thinking_touched
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.stage == CompactionLiveStage::Thinking)
        {
            self.thinking_open = true;
        }
        if let Event::SessionSummaryProgress {
            thinking: false,
            delta,
            ..
        } = event
            && !was_truncated
            && let Some(live) = &self.live
            && live.output_text.len() == prev_len + delta.len()
        {
            self.output_rc = Rc::from(live.output_text.as_str());
            append_output_chunks(&mut self.output_chunks, delta);
        } else {
            self.sync_text_caches();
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
        let Some(ses) = self.overview.compaction_live.as_mut() else {
            return;
        };
        if ses.refresh_in_flight {
            return;
        }
        ses.refresh_in_flight = true;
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
        ses.refresh_in_flight = false;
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
    /// Schedules exact Rune wake-ups only when a timer is actually due.
    pub(in crate::ui) fn poll_compaction_live(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(ses) = self.overview.compaction_live.as_mut() else {
            return false;
        };
        let mut changed = false;
        if let Some(due) = ses.copy_clear_at {
            if clock >= due {
                ses.copy_clear_at = None;
                ses.copy_state = CopyState::Idle;
                changed = true;
            } else {
                tx.wake_at_key(COMPACTION_COPY_WAKE, due);
            }
        }
        let needs_poll = ses.live.as_ref().is_some_and(|l| l.active && l.attempt > 1);
        if needs_poll {
            if clock >= ses.next_poll_at {
                let next = clock + 0.75;
                ses.next_poll_at = next;
                tx.wake_at_key(COMPACTION_POLL_WAKE, next);
                self.refresh_compaction_live();
            } else {
                tx.wake_at_key(COMPACTION_POLL_WAKE, ses.next_poll_at);
            }
        }
        changed
    }
}
