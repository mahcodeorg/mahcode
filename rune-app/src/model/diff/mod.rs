//! Pure-Rust diff, patch, file-change, and display-row logic.
//!
//! Ported from `frontend/src/lib/diff.ts`, `frontend/src/lib/patch.ts`,
//! `frontend/src/components/session/tools/fileChanges.ts`, and
//! `frontend/src/components/session/tools/diffRows.ts` (without syntax colours).

pub mod changes;
pub mod lines;
pub mod patch;
mod patch_envelope;
pub mod rows;
pub mod words;

#[cfg(test)]
mod changes_tests;
#[cfg(test)]
mod lines_tests;
#[cfg(test)]
mod patch_tests;
#[cfg(test)]
mod rows_tests;

pub use changes::{
    DIFF_TOOLS, DiffVerb, EDIT_CONTEXT_LINES, FileDiffModel, ToolDiff, arg_path, parse_args,
    short_path, tool_diff_for,
};
pub use lines::{
    DiffKind, DiffLine, DiffOp, DiffStats, Hunk, MAX_EDIT_DISTANCE, OpKind, diff_lines,
    diff_lines_from, diff_sequence, diff_stats, split_lines, to_hunks, trailing_skipped,
};
pub use patch::{FileStatus, PatchFile, parse_patch};
pub use rows::{DiffRow, MarkedSegment, build_rows, mark_line_ranges, separator_label};
pub use words::{WordDiff, pair_changed_lines, word_diff};
