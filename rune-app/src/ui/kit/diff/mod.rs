//! Diff view and collapsible diff card kit components.
//!
//! Draws rows directly with Rune `rich` text spans rather than `rune_kit::diff::DiffView`
//! so that column layout (old/new numbers, `2.5ch` marker, scrollable code), separator labels,
//! 60-row preview button, and our fuzzed `crate::model::diff` engine match the web spec exactly.
//! Syntax highlighting reuses `rune_kit::syntax::Highlighter`.

mod card;
mod palette;
mod prepare;
mod view;

pub use card::{DiffCardData, DiffCardStatus, DiffCardView, diff_card, diff_stats_badge};
pub use palette::DiffPalette;
pub use prepare::{MAX_HIGHLIGHT_CHARS, PreparedFileDiff, PreparedRow, TAB_WIDTH, TokenRun};
pub use view::{DIFF_PREVIEW_ROWS, DiffViewProps, ROW_HEIGHT, diff_view, format_thousands};
