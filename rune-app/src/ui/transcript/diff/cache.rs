//! Bounded LRU cache of prepared diffs (64 diff calls only) with `Send` background
//! preparation (diffing, word marks, syntax highlighting, and span resolution off-thread).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::Value;

use crate::model::diff::{DiffStats, DiffVerb, tool_diff_for};
use crate::ui::kit::diff::PreparedFileDiff;

use super::canonical::{
    canonical_diff_tool, estimate_lines, extract_header_hint, is_diff_tool_name,
};

/// Maximum number of diff calls kept in the prepared cache.
pub const DIFF_CACHE_CAP: usize = 64;
/// Diffs with more estimated lines than this prepare on a background thread.
pub const BG_PREPARE_LINES: usize = 1_000;

/// Prepared, `Send + Sync` diff payload ready for instant drawing.
pub struct PreparedEntry {
    pub args_hash: u64,
    pub verb: DiffVerb,
    pub replace_all: bool,
    pub stats: DiffStats,
    pub files: Vec<Arc<PreparedFileDiff>>,
    pub raw_args: String,
}

enum CacheSlot {
    Ready(Arc<PreparedEntry>),
    /// Invalid or empty args for a diff tool (never ordinary tools like read/shell).
    BadArgs(u64),
}

struct BgResult {
    call_id: String,
    args_hash: u64,
    entry: Option<Arc<PreparedEntry>>,
}

pub enum DiffLookup {
    NotDiff,
    Pending {
        est_lines: usize,
        verb: DiffVerb,
        hint_path: Option<String>,
    },
    Ready(Arc<PreparedEntry>),
}

/// Computes a stable hash of `(tool_name, args)`.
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
    raw_args: &Value,
) -> Option<Arc<PreparedEntry>> {
    let diff = tool_diff_for(name, canon_args)?;
    let files = diff
        .files
        .iter()
        .map(PreparedFileDiff::from_model)
        .collect();
    let pretty = serde_json::to_string_pretty(raw_args).unwrap_or_else(|_| raw_args.to_string());
    Some(Arc::new(PreparedEntry {
        args_hash,
        verb: diff.verb,
        replace_all: diff.replace_all,
        stats: diff.stats,
        files,
        raw_args: pretty,
    }))
}

pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Bounded LRU cache of prepared diffs, keeping ordinary tools out of the cache completely.
pub struct DiffCache {
    slots: HashMap<String, CacheSlot>,
    order: VecDeque<String>,
    /// Precomputed hashes keyed by call id (computed once when rows change, not on every frame).
    sigs: HashMap<String, u64>,
    pending: HashSet<(String, u64)>,
    tx: Sender<BgResult>,
    rx: Receiver<BgResult>,
    waker: Option<Waker>,
    pub prepared_count: usize,
    pub hash_count: usize,
}

impl Default for DiffCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DiffCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            slots: HashMap::new(),
            order: VecDeque::new(),
            sigs: HashMap::new(),
            pending: HashSet::new(),
            tx,
            rx,
            waker: None,
            prepared_count: 0,
            hash_count: 0,
        }
    }

    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.order.clear();
        self.sigs.clear();
        self.pending.clear();
        while self.rx.try_recv().is_ok() {}
    }

    /// Moves finished background diffs into the cache. Returns `true` if any landed.
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(res) = self.rx.try_recv() {
            self.pending.remove(&(res.call_id.clone(), res.args_hash));
            match res.entry {
                Some(entry) => {
                    self.prepared_count += 1;
                    self.insert(res.call_id, CacheSlot::Ready(entry));
                }
                None => self.insert(res.call_id, CacheSlot::BadArgs(res.args_hash)),
            }
            changed = true;
        }
        changed
    }

    fn touch(&mut self, id: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == id) {
            self.order.remove(pos);
        }
        self.order.push_back(id.to_owned());
    }

    fn insert(&mut self, id: String, slot: CacheSlot) {
        self.slots.insert(id.clone(), slot);
        self.touch(&id);
        while self.order.len() > DIFF_CACHE_CAP {
            if let Some(oldest) = self.order.pop_front() {
                self.slots.remove(&oldest);
                self.sigs.remove(&oldest);
            }
        }
    }

    /// Invalidates cached hash for a call id when its arguments change (e.g. row rebuild).
    pub fn note_args_changed(&mut self, call_id: &str) {
        self.sigs.remove(call_id);
    }

    pub fn cached_stats(&self, call_id: &str) -> Option<DiffStats> {
        match self.slots.get(call_id)? {
            CacheSlot::Ready(entry) => Some(entry.stats),
            CacheSlot::BadArgs(_) => None,
        }
    }

    pub fn sig_count(&self) -> usize {
        self.sigs.len()
    }

    pub fn get_or_prepare(&mut self, call_id: &str, raw_name: &str, args: &Value) -> DiffLookup {
        // Fast reject: ordinary tools never hash, never allocate, and never enter the cache.
        if !is_diff_tool_name(raw_name) {
            return DiffLookup::NotDiff;
        }
        self.drain();

        // Reuse cached signature when present so repeated frames do zero hashing.
        if let Some(&sig) = self.sigs.get(call_id)
            && let Some(slot) = self.slots.get(call_id)
        {
            match slot {
                CacheSlot::Ready(entry) if entry.args_hash == sig => {
                    let e = Arc::clone(entry);
                    self.touch(call_id);
                    return DiffLookup::Ready(e);
                }
                CacheSlot::BadArgs(eh) if *eh == sig => return DiffLookup::NotDiff,
                _ => {}
            }
        }

        let Some((name, canon_args)) = canonical_diff_tool(raw_name, args) else {
            return DiffLookup::NotDiff;
        };

        let h = *self.sigs.entry(call_id.to_owned()).or_insert_with(|| {
            self.hash_count += 1;
            hash_tool_args(raw_name, args)
        });

        let est = estimate_lines(&canon_args);
        if est > BG_PREPARE_LINES {
            let (verb, hint_path) = extract_header_hint(name, &canon_args);
            let pkey = (call_id.to_owned(), h);
            if self.pending.insert(pkey) {
                let tx = self.tx.clone();
                let waker = self.waker.clone();
                let cid = call_id.to_owned();
                let raw_clone = args.clone();
                std::thread::spawn(move || {
                    let entry = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        build_entry(h, name, &canon_args, &raw_clone)
                    }))
                    .ok()
                    .flatten();
                    let _ = tx.send(BgResult {
                        call_id: cid,
                        args_hash: h,
                        entry,
                    });
                    if let Some(wake) = waker {
                        wake();
                    }
                });
            }
            return DiffLookup::Pending {
                est_lines: est,
                verb,
                hint_path,
            };
        }

        match build_entry(h, name, &canon_args, args) {
            Some(entry) => {
                self.prepared_count += 1;
                self.insert(call_id.to_owned(), CacheSlot::Ready(Arc::clone(&entry)));
                DiffLookup::Ready(entry)
            }
            None => {
                self.insert(call_id.to_owned(), CacheSlot::BadArgs(h));
                DiffLookup::NotDiff
            }
        }
    }
}
