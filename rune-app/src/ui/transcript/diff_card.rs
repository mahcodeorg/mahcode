//! Transcript integration for diff cards: canonical tool matching, bounded LRU cache
//! of prepared diffs (64 calls), background preparation for large diffs (> 1,000 lines),
//! and per-call UI state (closed, raw open, show all).

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{El, Tx};
use serde_json::Value;

use crate::model::diff::{DiffStats, DiffVerb, ToolDiff, tool_diff_for};
use crate::model::types::ToolCall;
use crate::ui::State;
use crate::ui::kit::Theme;
use crate::ui::kit::diff::{
    DiffCardData, DiffCardStatus, DiffCardView, PreparedFileDiff, diff_card,
};

/// Diff cards open by default in the transcript, matching `DIFF_CARD_DEFAULT_OPEN`.
pub const DIFF_CARD_DEFAULT_OPEN: bool = true;
/// Maximum number of calls kept in the prepared diff cache.
pub const DIFF_CACHE_CAP: usize = 64;
/// Diffs with more estimated lines than this prepare on a background thread.
pub const BG_PREPARE_LINES: usize = 1_000;

fn hash_args(name: &str, args: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    args.to_string().hash(&mut hasher);
    hasher.finish()
}

/// Maps external-engine names and `mcp__<server>__<tool>` prefixes onto native diff tool names.
pub fn canonical_diff_tool(raw_name: &str, args: &Value) -> Option<(&'static str, Value)> {
    let base = raw_name
        .rsplit_once("__")
        .map_or(raw_name, |(_, rest)| rest);
    match base {
        "Edit" => Some(("edit", args.clone())),
        "MultiEdit" => Some(("multiedit", args.clone())),
        "Write" => Some(("write", args.clone())),
        "NotebookEdit" => {
            let obj = args.as_object()?;
            Some((
                "edit",
                serde_json::json!({
                    "path": obj.get("notebook_path").cloned().unwrap_or(Value::Null),
                    "old_string": "",
                    "new_string": obj.get("new_source").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "edit_file" => {
            let obj = args.as_object()?;
            if let Some(edits) = obj.get("Edits") {
                return Some((
                    "multiedit",
                    serde_json::json!({
                        "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                        "edits": normalize_chunks(edits),
                    }),
                ));
            }
            Some((
                "edit",
                serde_json::json!({
                    "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                    "old_string": obj.get("Target").cloned().unwrap_or(Value::String(String::new())),
                    "new_string": obj.get("Replacement").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "replace_file_content" => {
            let obj = args.as_object()?;
            Some((
                "edit",
                serde_json::json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "old_string": obj.get("TargetContent").cloned().unwrap_or(Value::String(String::new())),
                    "new_string": obj.get("ReplacementContent").cloned().unwrap_or(Value::String(String::new())),
                    "replace_all": obj.get("AllowMultiple") == Some(&Value::Bool(true)),
                }),
            ))
        }
        "multi_replace_file_content" => {
            let obj = args.as_object()?;
            let edits = obj
                .get("ReplacementChunks")
                .map(normalize_chunks)
                .unwrap_or_default();
            Some((
                "multiedit",
                serde_json::json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "edits": edits,
                }),
            ))
        }
        "write_to_file" => {
            let obj = args.as_object()?;
            Some((
                "write",
                serde_json::json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "content": obj.get("CodeContent").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "write_file" => {
            if let Some(obj) = args.as_object()
                && obj.contains_key("Path")
            {
                return Some((
                    "write",
                    serde_json::json!({
                        "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                        "content": obj.get("Content").cloned().unwrap_or(Value::String(String::new())),
                    }),
                ));
            }
            Some(("write", args.clone()))
        }
        "edit" | "str_replace" | "replace" => Some(("edit", args.clone())),
        "multiedit" | "multi_edit" => Some(("multiedit", args.clone())),
        "write" | "create" | "create_file" => Some(("write", args.clone())),
        "patch" | "apply_patch" => Some(("patch", args.clone())),
        _ => None,
    }
}

fn normalize_chunks(value: &Value) -> Value {
    let list = match value {
        Value::Array(arr) => arr.clone(),
        Value::String(s) => serde_json::from_str::<Vec<Value>>(s).unwrap_or_default(),
        _ => return Value::Array(Vec::new()),
    };
    let mapped: Vec<Value> = list
        .into_iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let old = obj
                .get("TargetContent")
                .or_else(|| obj.get("Target"))
                .cloned()
                .unwrap_or(Value::String(String::new()));
            let new = obj
                .get("ReplacementContent")
                .or_else(|| obj.get("Replacement"))
                .cloned()
                .unwrap_or(Value::String(String::new()));
            Some(serde_json::json!({ "old_string": old, "new_string": new }))
        })
        .collect();
    Value::Array(mapped)
}

fn estimate_lines(args: &Value) -> usize {
    let parsed = match args {
        Value::String(s) => serde_json::from_str::<Value>(s).ok(),
        other => Some(other.clone()),
    };
    let Some(Value::Object(map)) = parsed else {
        return 0;
    };
    let mut total = 0usize;
    for key in [
        "content",
        "text",
        "value",
        "file_text",
        "patch",
        "diff",
        "input",
        "old_string",
        "new_string",
        "oldString",
        "newString",
        "old_str",
        "new_str",
    ] {
        if let Some(Value::String(s)) = map.get(key) {
            total += s.bytes().filter(|&b| b == b'\n').count() + usize::from(!s.is_empty());
        }
    }
    total
}

pub struct PreparedEntry {
    args_hash: u64,
    verb: DiffVerb,
    replace_all: bool,
    stats: DiffStats,
    files: Vec<Rc<PreparedFileDiff>>,
    raw_args: String,
}

enum CacheSlot {
    Ready(Rc<PreparedEntry>),
    NotDiff(u64),
}

struct BgResult {
    call_id: String,
    args_hash: u64,
    diff: Option<ToolDiff>,
    raw_args: String,
}

pub enum DiffLookup {
    NotDiff,
    Pending { est_lines: usize },
    Ready(Rc<PreparedEntry>),
}

/// Bounded LRU cache of prepared diffs, preparing large diffs on a background thread.
pub struct DiffCache {
    slots: HashMap<String, CacheSlot>,
    order: VecDeque<String>,
    pending: HashSet<(String, u64)>,
    tx: Sender<BgResult>,
    rx: Receiver<BgResult>,
    pub prepared_count: usize,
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
            pending: HashSet::new(),
            tx,
            rx,
            prepared_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.order.clear();
        self.pending.clear();
        while self.rx.try_recv().is_ok() {}
    }

    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(res) = self.rx.try_recv() {
            self.pending.remove(&(res.call_id.clone(), res.args_hash));
            match res.diff {
                Some(diff) => {
                    let files = diff
                        .files
                        .iter()
                        .map(PreparedFileDiff::from_model)
                        .collect();
                    let entry = PreparedEntry {
                        args_hash: res.args_hash,
                        verb: diff.verb,
                        replace_all: diff.replace_all,
                        stats: diff.stats,
                        files,
                        raw_args: res.raw_args,
                    };
                    self.prepared_count += 1;
                    self.insert(res.call_id, CacheSlot::Ready(Rc::new(entry)));
                }
                None => self.insert(res.call_id, CacheSlot::NotDiff(res.args_hash)),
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
            }
        }
    }

    pub fn get_or_prepare(&mut self, call_id: &str, raw_name: &str, args: &Value) -> DiffLookup {
        self.drain();
        let h = hash_args(raw_name, args);
        if let Some(slot) = self.slots.get(call_id) {
            match slot {
                CacheSlot::Ready(entry) if entry.args_hash == h => {
                    let e = Rc::clone(entry);
                    self.touch(call_id);
                    return DiffLookup::Ready(e);
                }
                CacheSlot::NotDiff(eh) if *eh == h => return DiffLookup::NotDiff,
                _ => {}
            }
        }

        let Some((name, canon_args)) = canonical_diff_tool(raw_name, args) else {
            self.insert(call_id.to_owned(), CacheSlot::NotDiff(h));
            return DiffLookup::NotDiff;
        };
        let est = estimate_lines(&canon_args);
        if est > BG_PREPARE_LINES {
            let pkey = (call_id.to_owned(), h);
            if self.pending.insert(pkey) {
                let tx = self.tx.clone();
                let cid = call_id.to_owned();
                let raw_clone = args.clone();
                std::thread::spawn(move || {
                    let diff = tool_diff_for(name, &canon_args);
                    let raw_args = serde_json::to_string_pretty(&raw_clone)
                        .unwrap_or_else(|_| raw_clone.to_string());
                    let _ = tx.send(BgResult {
                        call_id: cid,
                        args_hash: h,
                        diff,
                        raw_args,
                    });
                });
            }
            return DiffLookup::Pending { est_lines: est };
        }

        match build_entry(h, name, &canon_args, args) {
            Some(entry) => {
                self.prepared_count += 1;
                let rc = Rc::new(entry);
                self.insert(call_id.to_owned(), CacheSlot::Ready(Rc::clone(&rc)));
                DiffLookup::Ready(rc)
            }
            None => {
                self.insert(call_id.to_owned(), CacheSlot::NotDiff(h));
                DiffLookup::NotDiff
            }
        }
    }
}

fn build_entry(
    args_hash: u64,
    name: &str,
    canon_args: &Value,
    raw_args: &Value,
) -> Option<PreparedEntry> {
    let diff = tool_diff_for(name, canon_args)?;
    let files = diff
        .files
        .iter()
        .map(PreparedFileDiff::from_model)
        .collect();
    let pretty = serde_json::to_string_pretty(raw_args).unwrap_or_else(|_| raw_args.to_string());
    Some(PreparedEntry {
        args_hash,
        verb: diff.verb,
        replace_all: diff.replace_all,
        stats: diff.stats,
        files,
        raw_args: pretty,
    })
}

/// Per-chat UI choices for diff cards, keyed by tool call id.
#[derive(Default)]
pub struct DiffUiState {
    pub closed: HashSet<String>,
    pub raw_open: HashSet<String>,
    pub show_all: HashSet<(String, usize)>,
    pub cache: RefCell<DiffCache>,
}

impl DiffUiState {
    pub fn clear(&mut self) {
        self.closed.clear();
        self.raw_open.clear();
        self.show_all.clear();
        self.cache.borrow_mut().clear();
    }

    pub fn toggle_open(&mut self, call_id: &str) {
        if !self.closed.remove(call_id) {
            self.closed.insert(call_id.to_owned());
        }
    }

    pub fn toggle_raw(&mut self, call_id: &str) {
        if !self.raw_open.remove(call_id) {
            self.raw_open.insert(call_id.to_owned());
        }
    }

    pub fn expand_file(&mut self, call_id: &str, file_idx: usize) {
        self.show_all.insert((call_id.to_owned(), file_idx));
    }

    pub fn prepared_count(&self) -> usize {
        self.cache.borrow().prepared_count
    }
}

/// Draws a diff card if `call` produces a diff; returns `None` so callers keep the plain row.
pub fn try_view(
    s: &State,
    theme: &Theme,
    row_key: &str,
    call: &ToolCall,
    running: bool,
    narrow: bool,
) -> Option<El> {
    let call_id = if call.id.is_empty() {
        row_key
    } else {
        call.id.as_str()
    };
    let status = if call.is_error {
        DiffCardStatus::Failed
    } else if call.result.is_some() {
        DiffCardStatus::Done
    } else if running {
        DiffCardStatus::Running
    } else {
        DiffCardStatus::Done
    };

    let (data, placeholder_rows) =
        match s
            .diff_ui
            .cache
            .borrow_mut()
            .get_or_prepare(call_id, &call.tool_name, &call.arguments)
        {
            DiffLookup::NotDiff => return None,
            DiffLookup::Pending { est_lines } => (
                DiffCardData {
                    key: format!("diff-{call_id}"),
                    verb: DiffVerb::Write,
                    status,
                    replace_all: false,
                    stats: DiffStats::default(),
                    files: Vec::new(),
                    output: call.result.clone(),
                    raw_args: String::new(),
                },
                Some(est_lines),
            ),
            DiffLookup::Ready(entry) => (
                DiffCardData {
                    key: format!("diff-{call_id}"),
                    verb: entry.verb,
                    status,
                    replace_all: entry.replace_all,
                    stats: entry.stats,
                    files: entry.files.clone(),
                    output: call.result.clone(),
                    raw_args: entry.raw_args.clone(),
                },
                None,
            ),
        };

    let open = DIFF_CARD_DEFAULT_OPEN && !s.diff_ui.closed.contains(call_id);
    let raw_open = s.diff_ui.raw_open.contains(call_id);
    let show_all_files: Vec<bool> = (0..data.files.len())
        .map(|i| s.diff_ui.show_all.contains(&(call_id.to_owned(), i)))
        .collect();
    let card_key = data.key.clone();
    let (id_toggle, id_raw, id_more) = (call_id.to_owned(), call_id.to_owned(), call_id.to_owned());
    let (k_toggle, k_raw, k_more) = (card_key.clone(), card_key.clone(), card_key);

    Some(diff_card(
        theme,
        DiffCardView {
            data: &data,
            open,
            animating: false,
            raw_open,
            show_all_files: &show_all_files,
            touch: narrow,
            show_all_badge: !narrow,
            placeholder_rows,
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_toggle}-head"));
            st.diff_ui.toggle_open(&id_toggle);
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_raw}-raw"));
            st.diff_ui.toggle_raw(&id_raw);
        },
        move |st: &mut State, file_idx| {
            let _ = &k_more;
            st.diff_ui.expand_file(&id_more, file_idx);
        },
    ))
}
