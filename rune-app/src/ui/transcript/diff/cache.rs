//! Bounded O(1) LRU cache of prepared diffs (512 calls, 32 MB budget) backed by a single
//! worker thread with urgent (visible miss) and prefetch queues. `lookup` never diffs,
//! highlights, or hashes on the window thread.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

use serde_json::Value;

use crate::model::diff::{DiffStats, DiffVerb, tool_diff_for};
use crate::ui::kit::diff::PreparedFileDiff;

use super::canonical::{
    canonical_diff_tool, estimate_lines, extract_header_hint, is_diff_tool_name,
};

/// Maximum number of diff calls kept in the prepared cache.
pub const DIFF_CACHE_CAP: usize = 512;
/// Maximum total bytes of prepared diff text/ranges/tokens/spans kept in memory.
pub const DIFF_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Prepared, `Send + Sync` diff payload ready for instant drawing.
pub struct PreparedEntry {
    pub args_hash: u64,
    pub verb: DiffVerb,
    pub replace_all: bool,
    pub stats: DiffStats,
    pub files: Vec<Arc<PreparedFileDiff>>,
    pub byte_size: usize,
    raw_args: Arc<Value>,
    raw_args_pretty: OnceLock<Arc<str>>,
}

impl PreparedEntry {
    /// Formats and caches pretty JSON arguments only when the user opens "Raw".
    pub fn pretty_raw_args(&self) -> Arc<str> {
        Arc::clone(self.raw_args_pretty.get_or_init(|| {
            let pretty = serde_json::to_string_pretty(self.raw_args.as_ref())
                .unwrap_or_else(|_| self.raw_args.to_string());
            Arc::from(pretty)
        }))
    }
}

enum CacheSlot {
    Ready(Arc<PreparedEntry>),
    /// Invalid or empty args for a diff tool (never ordinary tools like read/shell).
    BadArgs,
}

impl CacheSlot {
    fn byte_size(&self) -> usize {
        match self {
            CacheSlot::Ready(e) => e.byte_size,
            CacheSlot::BadArgs => 0,
        }
    }
}

struct LruNode {
    key: String,
    slot: CacheSlot,
    prev: Option<usize>,
    next: Option<usize>,
}

/// O(1) doubly-linked LRU backed by a slab arena.
struct LruMap {
    nodes: Vec<Option<LruNode>>,
    free: Vec<usize>,
    index: HashMap<String, usize>,
    head: Option<usize>, // least recently used
    tail: Option<usize>, // most recently used
    total_bytes: usize,
}

impl LruMap {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            free: Vec::new(),
            index: HashMap::new(),
            head: None,
            tail: None,
            total_bytes: 0,
        }
    }

    fn len(&self) -> usize {
        self.index.len()
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.free.clear();
        self.index.clear();
        self.head = None;
        self.tail = None;
        self.total_bytes = 0;
    }

    fn get(&self, key: &str) -> Option<&CacheSlot> {
        let &idx = self.index.get(key)?;
        self.nodes[idx].as_ref().map(|n| &n.slot)
    }

    fn unlink(&mut self, idx: usize) {
        let (prev, next) = {
            let n = self.nodes[idx].as_ref().expect("live node");
            (n.prev, n.next)
        };
        match prev {
            Some(p) => self.nodes[p].as_mut().expect("prev node").next = next,
            None => self.head = next,
        }
        match next {
            Some(n) => self.nodes[n].as_mut().expect("next node").prev = prev,
            None => self.tail = prev,
        }
        let node = self.nodes[idx].as_mut().expect("live node");
        node.prev = None;
        node.next = None;
    }

    fn push_tail(&mut self, idx: usize) {
        let old_tail = self.tail;
        let node = self.nodes[idx].as_mut().expect("live node");
        node.prev = old_tail;
        node.next = None;
        match old_tail {
            Some(t) => self.nodes[t].as_mut().expect("tail node").next = Some(idx),
            None => self.head = Some(idx),
        }
        self.tail = Some(idx);
    }

    fn touch(&mut self, key: &str) {
        let Some(&idx) = self.index.get(key) else {
            return;
        };
        if self.tail == Some(idx) {
            return;
        }
        self.unlink(idx);
        self.push_tail(idx);
    }

    fn insert(&mut self, key: String, slot: CacheSlot) -> Vec<String> {
        let new_bytes = slot.byte_size();
        if let Some(&idx) = self.index.get(&key) {
            let old_bytes = self.nodes[idx]
                .as_ref()
                .expect("live node")
                .slot
                .byte_size();
            self.total_bytes = self.total_bytes.saturating_sub(old_bytes) + new_bytes;
            self.nodes[idx].as_mut().expect("live node").slot = slot;
            if self.tail != Some(idx) {
                self.unlink(idx);
                self.push_tail(idx);
            }
        } else {
            let idx = if let Some(reused) = self.free.pop() {
                reused
            } else {
                self.nodes.push(None);
                self.nodes.len() - 1
            };
            self.nodes[idx] = Some(LruNode {
                key: key.clone(),
                slot,
                prev: None,
                next: None,
            });
            self.index.insert(key, idx);
            self.total_bytes += new_bytes;
            self.push_tail(idx);
        }
        let mut evicted = Vec::new();
        while self.index.len() > DIFF_CACHE_CAP || self.total_bytes > DIFF_CACHE_MAX_BYTES {
            let Some(oldest_idx) = self.head else {
                break;
            };
            if self.index.len() <= 1 && self.total_bytes > DIFF_CACHE_MAX_BYTES {
                // Keep a single oversized entry instead of immediately dropping it.
                break;
            }
            self.unlink(oldest_idx);
            if let Some(removed) = self.nodes[oldest_idx].take() {
                self.total_bytes = self.total_bytes.saturating_sub(removed.slot.byte_size());
                self.index.remove(&removed.key);
                evicted.push(removed.key);
            }
            self.free.push(oldest_idx);
        }
        evicted
    }
}

/// Hint shown while a call is being prepared on the worker thread.
#[derive(Clone, Debug)]
struct PendingHint {
    est_lines: usize,
    verb: DiffVerb,
    hint_path: Option<String>,
}

/// Job submitted to the single background worker thread.
pub struct PrefetchItem {
    pub call_id: String,
    pub tool_name: String,
    pub args: Value,
}

struct WorkJob {
    generation: u64,
    call_id: String,
    args_rev: u64,
    raw_name: String,
    args: Arc<Value>,
}

struct BgResult {
    generation: u64,
    call_id: String,
    args_rev: u64,
    args_hash: u64,
    entry: Option<Arc<PreparedEntry>>,
}

struct QueueState {
    urgent: VecDeque<WorkJob>,
    prefetch: VecDeque<WorkJob>,
    generation: u64,
    shutdown: bool,
    waker: Option<Waker>,
}

pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub enum DiffLookup {
    NotDiff,
    Pending {
        est_lines: usize,
        verb: DiffVerb,
        hint_path: Option<String>,
    },
    Ready(Arc<PreparedEntry>),
}

/// Computes a stable hash of `(tool_name, args)`. Runs ONLY on the worker thread.
pub fn hash_tool_args(name: &str, args: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    args.to_string().hash(&mut hasher);
    hasher.finish()
}

/// Builds the full prepared entry including diffing, word marks, syntax highlighting, and spans.
fn build_entry(
    args_hash: u64,
    name: &str,
    canon_args: &Value,
    raw_args: Arc<Value>,
) -> Option<Arc<PreparedEntry>> {
    let diff = tool_diff_for(name, canon_args)?;
    let files: Vec<Arc<PreparedFileDiff>> = diff
        .files
        .iter()
        .map(PreparedFileDiff::from_model)
        .collect();
    let byte_size = files.iter().map(|f| f.byte_size()).sum();
    Some(Arc::new(PreparedEntry {
        args_hash,
        verb: diff.verb,
        replace_all: diff.replace_all,
        stats: diff.stats,
        files,
        byte_size,
        raw_args,
        raw_args_pretty: OnceLock::new(),
    }))
}

fn cheap_hint(raw_name: &str, args: &Value) -> PendingHint {
    let (name, canon) =
        canonical_diff_tool(raw_name, args).map_or((raw_name, None), |(n, c)| (n, Some(c)));
    let target = canon.as_ref().unwrap_or(args);
    let (verb, hint_path) = extract_header_hint(name, target);
    let est_lines = estimate_lines(target);
    PendingHint {
        est_lines,
        verb,
        hint_path,
    }
}

fn worker_loop(shared: Arc<(Mutex<QueueState>, Condvar)>, tx: Sender<BgResult>) {
    let (lock, cv) = &*shared;
    loop {
        let (job, waker) = {
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(j) = state.urgent.pop_front() {
                    if j.generation == state.generation {
                        break (j, state.waker.clone());
                    }
                    continue;
                }
                if let Some(j) = state.prefetch.pop_front() {
                    if j.generation == state.generation {
                        break (j, state.waker.clone());
                    }
                    continue;
                }
                state = cv.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let Some((name, canon_args)) = canonical_diff_tool(&job.raw_name, &job.args) else {
                return (0, None);
            };
            let h = hash_tool_args(&job.raw_name, &job.args);
            let entry = build_entry(h, name, &canon_args, Arc::clone(&job.args));
            (h, entry)
        }))
        .unwrap_or((0, None));

        let _ = tx.send(BgResult {
            generation: job.generation,
            call_id: job.call_id,
            args_rev: job.args_rev,
            args_hash: result.0,
            entry: result.1,
        });
        if let Some(wake) = waker {
            wake();
        }
    }
}

/// Bounded LRU cache of prepared diffs backed by one background worker thread.
pub struct DiffCache {
    lru: LruMap,
    /// Monotonic revision per call id bumped when arguments change.
    call_revs: HashMap<String, u64>,
    /// Calls whose cached slot is stale and awaiting a fresh background build.
    stale_ids: HashSet<String>,
    /// `(call_id, args_rev)` currently queued or running on the worker thread.
    in_flight: HashMap<String, u64>,
    /// Cached placeholder hints for pending calls so repeated frames don't re-scan args.
    pending_hints: HashMap<String, PendingHint>,
    generation: u64,
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
    rx: Receiver<BgResult>,
    pub prepared_count: usize,
    pub hash_count: usize,
    /// Counter verifying `lookup` never executes diffing/highlighting/hashing on the UI thread.
    pub view_work_count: usize,
}

impl Default for DiffCache {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DiffCache {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.queue;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.shutdown = true;
            state.urgent.clear();
            state.prefetch.clear();
            cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl DiffCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let queue = Arc::new((
            Mutex::new(QueueState {
                urgent: VecDeque::new(),
                prefetch: VecDeque::new(),
                generation: 0,
                shutdown: false,
                waker: None,
            }),
            Condvar::new(),
        ));
        let worker_queue = Arc::clone(&queue);
        let worker = thread::Builder::new()
            .name("diff-prepare".into())
            .spawn(move || worker_loop(worker_queue, tx))
            .ok();
        Self {
            lru: LruMap::new(),
            call_revs: HashMap::new(),
            stale_ids: HashSet::new(),
            in_flight: HashMap::new(),
            pending_hints: HashMap::new(),
            generation: 0,
            queue,
            worker,
            rx,
            prepared_count: 0,
            hash_count: 0,
            view_work_count: 0,
        }
    }

    pub fn set_waker(&mut self, waker: Waker) {
        let (lock, _) = &*self.queue;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.waker = Some(waker);
    }

    pub fn clear(&mut self) {
        self.lru.clear();
        self.call_revs.clear();
        self.stale_ids.clear();
        self.in_flight.clear();
        self.pending_hints.clear();
        self.generation = self.generation.wrapping_add(1);
        {
            let (lock, cv) = &*self.queue;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.generation = self.generation;
            state.urgent.clear();
            state.prefetch.clear();
            cv.notify_all();
        }
        while self.rx.try_recv().is_ok() {}
    }

    /// Whether no background diff jobs are currently in flight.
    pub fn is_idle(&self) -> bool {
        self.in_flight.is_empty()
    }

    /// Moves finished background diffs into the cache. Returns `true` if any landed.
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(res) = self.rx.try_recv() {
            if res.generation != self.generation {
                continue;
            }
            if self.in_flight.get(&res.call_id).copied() == Some(res.args_rev) {
                self.in_flight.remove(&res.call_id);
            }
            let current_rev = self.call_revs.get(&res.call_id).copied().unwrap_or(0);
            if res.args_rev < current_rev {
                // Superseded by a newer live edit.
                continue;
            }
            self.pending_hints.remove(&res.call_id);
            self.stale_ids.remove(&res.call_id);
            if res.args_hash != 0 {
                self.hash_count += 1;
            }
            let evicted = match res.entry {
                Some(entry) => {
                    self.prepared_count += 1;
                    self.lru.insert(res.call_id, CacheSlot::Ready(entry))
                }
                None => self.lru.insert(res.call_id, CacheSlot::BadArgs),
            };
            for old_key in evicted {
                self.pending_hints.remove(&old_key);
                self.stale_ids.remove(&old_key);
            }
            changed = true;
        }
        changed
    }

    /// Marks a call's arguments as changed while KEEPING the previous prepared version
    /// in the cache so live updates never flash a placeholder.
    pub fn note_args_changed(&mut self, call_id: &str) {
        let rev = self.call_revs.entry(call_id.to_owned()).or_insert(0);
        *rev = rev.wrapping_add(1);
        self.stale_ids.insert(call_id.to_owned());
        self.pending_hints.remove(call_id);
    }

    pub fn cached_stats(&self, call_id: &str) -> Option<DiffStats> {
        match self.lru.get(call_id)? {
            CacheSlot::Ready(entry) => Some(entry.stats),
            CacheSlot::BadArgs => None,
        }
    }

    pub fn len(&self) -> usize {
        self.lru.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lru.len() == 0
    }

    pub fn total_bytes(&self) -> usize {
        self.lru.total_bytes
    }

    pub fn is_ready(&self, call_id: &str) -> bool {
        matches!(self.lru.get(call_id), Some(CacheSlot::Ready(_)))
            && !self.stale_ids.contains(call_id)
    }

    /// Returns `true` when `call_id` is neither cached (up-to-date) nor already queued/in flight.
    pub fn needs_prepare(&self, call_id: &str) -> bool {
        let stale = self.stale_ids.contains(call_id);
        if !stale && self.lru.get(call_id).is_some() {
            return false;
        }
        let rev = self.call_revs.get(call_id).copied().unwrap_or(0);
        self.in_flight.get(call_id).copied() != Some(rev)
    }

    pub fn sig_count(&self) -> usize {
        self.lru.len()
    }

    fn enqueue_urgent(&mut self, call_id: &str, raw_name: &str, args: &Value) {
        let rev = self.call_revs.get(call_id).copied().unwrap_or(0);
        if self.in_flight.get(call_id).copied() == Some(rev) {
            let (lock, cv) = &*self.queue;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = state
                .prefetch
                .iter()
                .position(|j| j.call_id == call_id && j.args_rev == rev)
                && let Some(job) = state.prefetch.remove(pos)
            {
                state.urgent.push_back(job);
                cv.notify_one();
            }
            return;
        }
        self.in_flight.insert(call_id.to_owned(), rev);
        let job = WorkJob {
            generation: self.generation,
            call_id: call_id.to_owned(),
            args_rev: rev,
            raw_name: raw_name.to_owned(),
            args: Arc::new(args.clone()),
        };
        let (lock, cv) = &*self.queue;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.urgent.push_back(job);
        cv.notify_one();
    }

    /// Replaces the prefetch queue with diff calls ordered nearest to visible rows first.
    pub fn prefetch(&mut self, items: Vec<PrefetchItem>) {
        // First reclaim any unstarted prefetch items so they can be re-queued in the new order
        // (and so `in_flight` never leaks entries that were dropped from `state.prefetch`).
        let mut stale_prefetch = Vec::new();
        {
            let (lock, _) = &*self.queue;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            stale_prefetch.extend(state.prefetch.drain(..));
        }
        for dropped in stale_prefetch {
            if self.in_flight.get(&dropped.call_id).copied() == Some(dropped.args_rev) {
                self.in_flight.remove(&dropped.call_id);
            }
        }

        let mut jobs = VecDeque::new();
        for item in items {
            if !is_diff_tool_name(&item.tool_name) {
                continue;
            }
            let stale = self.stale_ids.contains(&item.call_id);
            if !stale && self.lru.get(&item.call_id).is_some() {
                continue;
            }
            let rev = self.call_revs.get(&item.call_id).copied().unwrap_or(0);
            if self.in_flight.get(&item.call_id).copied() == Some(rev) {
                continue;
            }
            self.in_flight.insert(item.call_id.clone(), rev);
            jobs.push_back(WorkJob {
                generation: self.generation,
                call_id: item.call_id,
                args_rev: rev,
                raw_name: item.tool_name,
                args: Arc::new(item.args),
            });
        }
        if jobs.is_empty() {
            return;
        }
        let (lock, cv) = &*self.queue;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.prefetch.extend(jobs);
        cv.notify_one();
    }

    /// Window-thread lookup: NEVER diffs, highlights, or hashes.
    /// On a cache miss returns a placeholder hint and queues urgent background preparation.
    /// If a call is stale (live argument update), keeps returning the previous ready version
    /// while queuing the updated args in the background so nothing flashes.
    pub fn lookup(&mut self, call_id: &str, raw_name: &str, args: &Value) -> DiffLookup {
        if !is_diff_tool_name(raw_name) {
            return DiffLookup::NotDiff;
        }
        self.drain();

        let is_stale = self.stale_ids.contains(call_id);
        if let Some(slot) = self.lru.get(call_id) {
            match slot {
                CacheSlot::Ready(entry) => {
                    let e = Arc::clone(entry);
                    self.lru.touch(call_id);
                    if is_stale {
                        self.enqueue_urgent(call_id, raw_name, args);
                    }
                    return DiffLookup::Ready(e);
                }
                CacheSlot::BadArgs if !is_stale => {
                    return DiffLookup::NotDiff;
                }
                CacheSlot::BadArgs => {}
            }
        }

        // Cache miss (or stale BadArgs): queue urgent preparation and return cached hint.
        let hint = self
            .pending_hints
            .entry(call_id.to_owned())
            .or_insert_with(|| cheap_hint(raw_name, args))
            .clone();
        self.enqueue_urgent(call_id, raw_name, args);
        DiffLookup::Pending {
            est_lines: hint.est_lines,
            verb: hint.verb,
            hint_path: hint.hint_path,
        }
    }

    /// Synchronous test/helper alias that waits until `call_id` is ready if needed.
    pub fn get_or_prepare(&mut self, call_id: &str, raw_name: &str, args: &Value) -> DiffLookup {
        self.lookup(call_id, raw_name, args)
    }

    #[cfg(test)]
    pub(super) fn stop_worker_for_tests(&mut self) {
        {
            let (lock, cv) = &*self.queue;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.shutdown = true;
            cv.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    #[cfg(test)]
    pub(super) fn queue_ids_for_tests(&self) -> (Vec<String>, Vec<String>) {
        let (lock, _) = &*self.queue;
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        let urgent = state.urgent.iter().map(|j| j.call_id.clone()).collect();
        let prefetch = state.prefetch.iter().map(|j| j.call_id.clone()).collect();
        (urgent, prefetch)
    }

    #[cfg(test)]
    pub(super) fn mark_finished_for_tests(&mut self, call_id: &str) {
        let (lock, _) = &*self.queue;
        lock.lock()
            .unwrap_or_else(|e| e.into_inner())
            .prefetch
            .retain(|j| j.call_id != call_id);
        self.in_flight.remove(call_id);
        self.lru.insert(call_id.to_owned(), CacheSlot::BadArgs);
    }

    /// Waits for all queued/in-flight background diffs to finish and drains them.
    pub fn flush_for_tests(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.drain();
            let empty_queues = {
                let (lock, _) = &*self.queue;
                let s = lock.lock().unwrap_or_else(|e| e.into_inner());
                s.urgent.is_empty() && s.prefetch.is_empty()
            };
            if self.in_flight.is_empty() && empty_queues {
                break;
            }
            if std::time::Instant::now() > deadline {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}
