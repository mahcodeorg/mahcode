//! OpenCode-inspired terminal dark theme.
//!
//! [`TuiTheme`] carries the semantic color palette used by every Ratatui
//! widget in the TUI, plus pre-configured [`Style`] helpers so widgets never
//! pick colors inline.

use ratatui::style::{Color, Style};

/// The terminal dark theme, modeled on OpenCode's polished terminal aesthetic:
/// near-black background, subtle surface elevation, cyan accents, and muted
/// secondary text.
///
/// All colors are specified as sRGB triples matching the hex values in the
/// design specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuiTheme {
    /// Base background (`#0a0a0a`).
    pub bg: Color,
    /// Raised surface for panels and blocks (`#121212`).
    pub surface: Color,
    /// Unfocused block borders (`#27272a`).
    pub border: Color,
    /// Focused/active block borders (`#22d3ee`).
    pub border_active: Color,
    /// Primary body text (`#e7e5e4`).
    pub text_primary: Color,
    /// Muted secondary text (`#a1a1aa`).
    pub text_muted: Color,
    /// Accent color for highlights and active borders (`#22d3ee`).
    pub accent: Color,
    /// Success / positive outcomes (`#34d399`).
    pub success: Color,
    /// Low emphasis success status, used for completed tool-card indicators.
    pub success_muted: Color,
    /// Warnings (`#fbbf24`).
    pub warning: Color,
    /// Errors / dangerous actions (`#f87171`).
    pub danger: Color,
}

impl Default for TuiTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl TuiTheme {
    /// OpenCode terminal dark theme palette.
    pub fn dark() -> Self {
        Self {
            bg: Color::Rgb(10, 10, 10),
            surface: Color::Rgb(18, 18, 18),
            border: Color::Rgb(39, 39, 42),
            border_active: Color::Rgb(34, 211, 238),
            text_primary: Color::Rgb(231, 229, 228),
            text_muted: Color::Rgb(161, 161, 170),
            accent: Color::Rgb(34, 211, 238),
            success: Color::Rgb(52, 211, 153),
            success_muted: Color::Rgb(54, 123, 94),
            warning: Color::Rgb(251, 191, 36),
            danger: Color::Rgb(248, 113, 113),
        }
    }

    /// Base style for every block: dark background on primary text.
    pub fn block_style(&self) -> Style {
        Style::default().bg(self.bg).fg(self.text_primary)
    }

    /// Style for a focused/active block: dark background on accent text.
    pub fn active_block_style(&self) -> Style {
        Style::default().bg(self.bg).fg(self.border_active)
    }

    /// Badge / pill style: surface background with accent text.
    pub fn badge_style(&self) -> Style {
        Style::default().bg(self.surface).fg(self.accent)
    }

    /// Code block style: surface background on primary text.
    pub fn code_style(&self) -> Style {
        Style::default().bg(self.surface).fg(self.text_primary)
    }

    /// Diff added-line style: green foreground on the default background.
    pub fn diff_added_style(&self) -> Style {
        Style::default().fg(self.success)
    }

    /// Diff removed-line style: red foreground on the default background.
    pub fn diff_removed_style(&self) -> Style {
        Style::default().fg(self.danger)
    }
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod theme_tests;
