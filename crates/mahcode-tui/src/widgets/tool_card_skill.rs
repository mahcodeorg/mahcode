//! Compact rendering helpers for skill tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::ToolCardWidget;

impl<'a> ToolCardWidget<'a> {
    /// Skill calls stay as a single compact summary row. Expanding reveals
    /// the structured arguments and the loaded skill contents/result.
    pub(super) fn render_skill(&self, lines: &mut Vec<Line<'static>>) {
        if !self.state.is_expanded {
            return;
        }
        let detail_style = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);
        if !self.state.arguments.is_null()
            && let Ok(pretty) = serde_json::to_string_pretty(&self.state.arguments)
        {
            for line in pretty.lines() {
                lines.push(Line::from(Span::styled(line.to_string(), detail_style)));
            }
        }
        if let Some(output) = &self.state.output {
            if !self.state.arguments.is_null() {
                lines.push(Line::from(""));
            }
            for line in output.lines() {
                lines.push(Line::from(Span::styled(line.to_string(), detail_style)));
            }
        }
    }
}
