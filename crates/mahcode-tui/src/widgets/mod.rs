//! Interactive TUI widgets for the `mahcode` terminal client.
//!
//! This module contains the core interactive widgets that make up the
//! OpenCode-inspired terminal interface:
//! - [`ThinkingWidget`] — collapsible chain-of-thought drawer with live
//!   spinner and timer ([`thinking`])
//! - [`ToolCardWidget`] — inline tool execution cards
//!   ([`tool_card`])
//! - [`TranscriptWidget`] — auto-scrolling chat viewport
//!   ([`transcript`])
//! - [`InputWidget`] — command & message input bar ([`input`])
//!
//! All widgets render onto a [`ratatui::buffer::Buffer`] through the
//! [`ratatui::widgets::Widget`] trait and draw colors exclusively from the
//! [`crate::theme::TuiTheme`] palette.

pub mod commands;
pub mod image_preview;
pub mod input;
pub mod skills;
mod terminal_text;
pub mod thinking;
pub mod tool_canonical;
pub mod tool_card;
pub mod transcript;

pub(crate) use terminal_text::{single_line, strip_terminal_controls};

pub use commands::{
    COMMAND_CATALOG, CommandSuggestion, CommandSuggestionState, CommandSuggestionsWidget,
    filter_commands, suggestion_popup_rect,
};
pub use input::{InputDraft, InputState, InputWidget};
pub use skills::{SkillSuggestion, SkillSuggestionState, SkillSuggestionsWidget, filter_skills};
pub use thinking::{ThinkingState, ThinkingWidget};
pub use tool_canonical::canonical_tool;
pub use tool_card::{ToolCardState, ToolCardWidget};
pub use transcript::{TranscriptItem, TranscriptState, TranscriptWidget};
