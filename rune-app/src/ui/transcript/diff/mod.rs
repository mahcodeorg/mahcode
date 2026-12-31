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
    DiffCardData, DiffCardStatus, DiffCardView, diff_card_with, preview_window,
};

pub mod cache;
#[cfg(test)]
mod cache_tests;
pub mod canonical;
#[cfg(test)]
mod canonical_tests;

pub use cache::{DIFF_CACHE_CAP, DIFF_CACHE_MAX_BYTES, DiffCache, DiffLookup, PrefetchItem};
pub use canonical::is_diff_tool_name;

/// Diff cards open by default in the transcript, matching `DIFF_CARD_DEFAULT_OPEN`.
pub const DIFF_CARD_DEFAULT_OPEN: bool = true;
/// Settle window matching `Spring::SMOOTH` for keeping closing bodies mounted while animating.
const ANIM_SETTLE_SECS: f64 = 0.42;

/// In-flight open/close animation state for one diff card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimState {
    /// Just clicked open; advances to `OpenMounted` on the first `poll` before `view`.
    OpenPending,
    /// Rendered once at height 0 so Rune's spring animates up from 0 on the next frame.
    OpenMounted,
    /// Animation running; deadline starts at the first `poll` after toggling.
    Settling(Option<f64>),
}

/// Per-chat UI choices and animation state for diff cards, keyed by tool call id.
#[derive(Default)]
pub struct DiffUiState {
    pub closed: HashSet<String>,
    pub raw_open: HashSet<String>,
    pub show_all: HashSet<(String, usize)>,
    pub show_all_patch_files: HashSet<String>,
    /// Cards currently animating open/close.
    pub animating: HashMap<String, AnimState>,
    pub clock: f64,
    /// Test-only switch to disable diff cards and fall back to plain tool rows.
    pub disabled: bool,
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
        self.show_all_patch_files.clear();
        self.animating.clear();
        self.cache.borrow_mut().clear();
    }

    pub fn note_args_changed(&self, call_id: &str) {
        self.cache.borrow_mut().note_args_changed(call_id);
    }

    pub fn prefetch(&self, items: Vec<PrefetchItem>) {
        self.cache.borrow_mut().prefetch(items);
    }

    pub fn view_work_count(&self) -> usize {
        self.cache.borrow().view_work_count
    }

    pub fn toggle_open(&mut self, call_id: &str, reduced_motion: bool) {
        let opening = self.closed.remove(call_id);
        if !opening {
            self.closed.insert(call_id.to_owned());
        }
        if reduced_motion {
            self.animating.remove(call_id);
        } else if opening {
            self.animating
                .insert(call_id.to_owned(), AnimState::OpenPending);
        } else {
            // Defer start timestamp to the first `poll` after the toggle so idle gaps never snap.
            self.animating
                .insert(call_id.to_owned(), AnimState::Settling(None));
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

    pub fn toggle_show_all(&mut self, call_id: &str, file_idx: usize) {
        let key = (call_id.to_owned(), file_idx);
        if !self.show_all.remove(&key) {
            self.show_all.insert(key);
        }
    }

    pub fn toggle_show_more_files(&mut self, call_id: &str) {
        if !self.show_all_patch_files.remove(call_id) {
            self.show_all_patch_files.insert(call_id.to_owned());
        }
    }

    /// Advances the animation clock and drains completed background diffs.
    /// Returns `true` while frames are still needed (including the settle frame so
    /// closing bodies unmount immediately).
    pub fn poll(&mut self, clock: f64) -> bool {
        self.clock = clock;
        let had_anim = !self.animating.is_empty();
        self.animating.retain(|_, state| match state {
            AnimState::OpenPending => {
                *state = AnimState::OpenMounted;
                true
            }
            AnimState::OpenMounted => {
                *state = AnimState::Settling(Some(clock + ANIM_SETTLE_SECS));
                true
            }
            AnimState::Settling(settle_at) => {
                let end = *settle_at.get_or_insert(clock + ANIM_SETTLE_SECS);
                clock < end
            }
        });
        let diffed = self.cache.borrow_mut().drain();
        diffed || had_anim
    }

    pub fn prepared_count(&self) -> usize {
        self.cache.borrow().prepared_count
    }

    pub fn hash_count(&self) -> usize {
        self.cache.borrow().hash_count
    }
}

/// Draws a diff card if `call` produces a diff; returns `None` so callers keep the plain row.
#[allow(clippy::too_many_arguments)]
pub fn try_view(
    s: &State,
    child_session: Option<&str>,
    theme: &Theme,
    row_key: &str,
    call: &ToolCall,
    running: bool,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    if s.diff_ui.disabled || !is_diff_tool_name(&call.tool_name) {
        return None;
    }
    let call_id = if call.id.is_empty() {
        row_key
    } else {
        call.id.as_str()
    };
    let scoped_id;
    let call_id = if let Some(session_id) = child_session {
        scoped_id = format!("child-{session_id}:{call_id}");
        scoped_id.as_str()
    } else {
        call_id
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

    let raw_open = s.diff_ui.raw_open.contains(call_id);
    let (data, placeholder_rows, hide_stats) =
        match s
            .diff_ui
            .cache
            .borrow_mut()
            .lookup(call_id, &call.tool_name, &call.arguments)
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
                    output: None,
                    raw_args: None,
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
                    output: None,
                    raw_args: raw_open.then(|| entry.pretty_raw_args()),
                },
                None,
                false,
            ),
        };

    let open = DIFF_CARD_DEFAULT_OPEN
        && !s.diff_ui.closed.contains(call_id)
        && !matches!(
            s.diff_ui.animating.get(call_id),
            Some(AnimState::OpenPending | AnimState::OpenMounted)
        );
    let animating = !reduced_motion && s.diff_ui.animating.contains_key(call_id);
    let show_all_files: Vec<bool> = (0..data.files.len())
        .map(|i| s.diff_ui.show_all.contains(&(call_id.to_owned(), i)))
        .collect();
    let show_all_patch_files = s.diff_ui.show_all_patch_files.contains(call_id);
    let anchor_rows: Vec<Option<usize>> = data
        .files
        .iter()
        .map(|f| preview_window(&f.rows, false).last_row_idx())
        .collect();
    let card_key = data.key.clone();
    let (id_toggle, id_raw, id_more, id_files) = (
        call_id.to_owned(),
        call_id.to_owned(),
        call_id.to_owned(),
        call_id.to_owned(),
    );
    let (k_toggle, k_raw, k_more, k_files) = (
        card_key.clone(),
        card_key.clone(),
        card_key.clone(),
        card_key,
    );

    let copy_args = data.raw_args.clone().map(|arguments| {
        crate::ui::copy::button(
            s,
            theme,
            &format!("copy-args-{call_id}"),
            "Copy arguments",
            narrow,
            move |_| arguments.to_string(),
        )
    });
    Some(diff_card_with(
        theme,
        DiffCardView {
            data: &data,
            open,
            animating,
            reduced_motion,
            raw_open,
            show_all_files: &show_all_files,
            show_all_patch_files,
            touch: narrow,
            show_all_badge: !narrow,
            placeholder_rows,
            hide_stats,
            output_override: call.result.as_deref(),
            own_selection_group: false,
        },
        copy_args,
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_toggle}-head"));
            st.diff_ui.toggle_open(&id_toggle, reduced_motion);
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_raw}-raw"));
            st.diff_ui.toggle_raw(&id_raw);
        },
        move |st: &mut State, file_idx, tx: &mut Tx| {
            let is_open = st.diff_ui.show_all.contains(&(id_more.clone(), file_idx));
            if is_open {
                tx.keep_on_screen(format!("{k_more}-head"));
            } else if let Some(last_idx) = anchor_rows.get(file_idx).copied().flatten() {
                tx.keep_on_screen(format!("{k_more}-f{file_idx}-c-{last_idx}"));
            }
            st.diff_ui.toggle_show_all(&id_more, file_idx);
        },
        move |st: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(format!("{k_files}-more-files"));
            st.diff_ui.toggle_show_more_files(&id_files);
        },
    ))
}
