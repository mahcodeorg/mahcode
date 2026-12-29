//! Transcript integration for diff cards: UI state, fold animation tracking,
//! bounded cache, and rendering hook.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{El, Tx};

use crate::model::diff::DiffStats;
use crate::model::types::ToolCall;
use crate::ui::State;
use crate::ui::kit::Theme;
use crate::ui::kit::diff::{
    DIFF_PREVIEW_ROWS, DiffCardData, DiffCardStatus, DiffCardView, diff_card,
};

pub mod cache;
pub mod canonical;
#[cfg(test)]
mod canonical_tests;

pub use cache::{DiffCache, DiffLookup};
pub use canonical::is_diff_tool_name;

/// Diff cards open by default in the transcript, matching `DIFF_CARD_DEFAULT_OPEN`.
pub const DIFF_CARD_DEFAULT_OPEN: bool = true;
/// Settle window matching `Spring::SMOOTH` for keeping closing bodies mounted while animating.
const ANIM_SETTLE_SECS: f64 = 0.42;

/// Per-chat UI choices and animation state for diff cards, keyed by tool call id.
#[derive(Default)]
pub struct DiffUiState {
    pub closed: HashSet<String>,
    pub raw_open: HashSet<String>,
    pub show_all: HashSet<(String, usize)>,
    /// Cards currently animating open/close mapped to the clock time when they settle.
    pub animating: HashMap<String, f64>,
    pub clock: f64,
    pub cache: RefCell<DiffCache>,
}

impl DiffUiState {
    pub fn connect_wake(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.cache.borrow_mut().set_waker(Arc::new(wake));
    }

    pub fn clear(&mut self) {
        self.closed.clear();
        self.raw_open.clear();
        self.show_all.clear();
        self.animating.clear();
        self.cache.borrow_mut().clear();
    }

    pub fn toggle_open(&mut self, call_id: &str, reduced_motion: bool) {
        if !self.closed.remove(call_id) {
            self.closed.insert(call_id.to_owned());
        }
        if reduced_motion {
            self.animating.remove(call_id);
        } else {
            self.animating
                .insert(call_id.to_owned(), self.clock + ANIM_SETTLE_SECS);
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

    /// Advances the animation clock and drains completed background diffs.
    /// Returns `true` while frames are still needed.
    pub fn poll(&mut self, clock: f64) -> bool {
        self.clock = clock;
        self.animating.retain(|_, settle_at| clock < *settle_at);
        let diffed = self.cache.borrow_mut().drain();
        diffed || !self.animating.is_empty()
    }

    pub fn prepared_count(&self) -> usize {
        self.cache.borrow().prepared_count
    }

    pub fn hash_count(&self) -> usize {
        self.cache.borrow().hash_count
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
    if !is_diff_tool_name(&call.tool_name) {
        return None;
    }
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
        DiffCardStatus::NoResult
    };

    let (data, placeholder_rows, hide_stats) =
        match s
            .diff_ui
            .cache
            .borrow_mut()
            .get_or_prepare(call_id, &call.tool_name, &call.arguments)
        {
            DiffLookup::NotDiff => return None,
            DiffLookup::Pending {
                est_lines,
                verb,
                hint_path,
            } => (
                DiffCardData {
                    key: format!("diff-{call_id}"),
                    verb,
                    status,
                    replace_all: false,
                    stats: DiffStats::default(),
                    files: Vec::new(),
                    hint_path,
                    output: call.result.clone(),
                    raw_args: String::new(),
                },
                Some(est_lines),
                true,
            ),
            DiffLookup::Ready(entry) => (
                DiffCardData {
                    key: format!("diff-{call_id}"),
                    verb: entry.verb,
                    status,
                    replace_all: entry.replace_all,
                    stats: entry.stats,
                    files: entry.files.clone(),
                    hint_path: None,
                    output: call.result.clone(),
                    raw_args: entry.raw_args.clone(),
                },
                None,
                false,
            ),
        };

    let open = DIFF_CARD_DEFAULT_OPEN && !s.diff_ui.closed.contains(call_id);
    let animating = s.diff_ui.animating.contains_key(call_id);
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
            animating,
            raw_open,
            show_all_files: &show_all_files,
            touch: narrow,
            show_all_badge: !narrow,
            placeholder_rows,
            hide_stats,
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_toggle}-head"));
            st.diff_ui.toggle_open(&id_toggle, false);
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_raw}-raw"));
            st.diff_ui.toggle_raw(&id_raw);
        },
        move |st: &mut State, file_idx, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_more}-f{file_idx}-c-{DIFF_PREVIEW_ROWS}"));
            st.diff_ui.expand_file(&id_more, file_idx);
        },
    ))
}
