//! Compact rendering helpers for skill tool cards.

use ratatui::text::Line;

use super::{ToolCardWidget, tool_card_compact};

impl<'a> ToolCardWidget<'a> {
    /// Skill calls stay as a single compact summary row. Expanding reveals
    /// the structured arguments and the loaded skill contents/result.
    pub(super) fn render_skill(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        tool_card_compact::render_details(self, lines, width);
    }
}
