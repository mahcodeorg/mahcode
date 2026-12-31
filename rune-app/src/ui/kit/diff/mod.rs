//! Diff view and collapsible diff card kit components.
//!
//! Draws rows directly with Rune `rich` text spans rather than `rune_kit::diff::DiffView`
//! so that column layout (old/new numbers, `2.5ch` marker, scrollable code), separator labels,
//! 12-row preview with smart start and show more/less, and our fuzzed `crate::model::diff` engine
//! match the web spec. Syntax highlighting reuses `rune_kit::syntax::Highlighter`.

mod card;
mod palette;
mod prepare;
mod view;

pub use card::{
    DIFF_PREVIEW_FILES, DiffCardData, DiffCardStatus, DiffCardView, FOOTER_OUTPUT_MAX_CHARS,
    diff_card, diff_card_with, diff_stats_badge, first_line_preview, preview_placeholder_height,
};
pub use palette::{DIMMED_ALPHA, DiffInk, DiffPalette, dim_color};
pub use prepare::{MAX_HIGHLIGHT_CHARS, PreparedFileDiff, PreparedRow, TAB_WIDTH, TokenRun};
pub use view::{
    DIFF_PREVIEW_LEAD_CONTEXT, DIFF_PREVIEW_ROWS, DIFF_PREVIEW_SKIP_THRESHOLD, DIFF_WHOLE_MAX_ROWS,
    DiffViewProps, PreviewWindow, ROW_HEIGHT, SHOW_MORE_HEIGHT, diff_view, format_thousands,
    preview_window,
};
