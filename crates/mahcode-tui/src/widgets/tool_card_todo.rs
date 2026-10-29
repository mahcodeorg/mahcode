//! Compact rendering helpers for todo tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::{ToolCardWidget, append_output_lines};

impl<'a> ToolCardWidget<'a> {
    pub(super) fn title_style(&self, name: &str) -> Style {
        let mut style = Style::default().fg(self.theme.text_primary);
        if matches!(name, "todo" | "write")
            || (matches!(name, "read" | "skill" | "agents" | "glob")
                && !self.state.is_error
                && (self.state.completed || self.state.output.is_some()))
        {
            style = style.fg(self.theme.text_muted).add_modifier(Modifier::DIM);
        }
        style.add_modifier(Modifier::BOLD)
    }

    pub(super) fn todo_summary(&self) -> String {
        let action = self
            .state
            .arguments
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("update");
        let title = self.state.arguments.get("title").and_then(Value::as_str);
        if let Some(title) = title {
            return format!("todo {action}: {title}");
        }
        match self.state.arguments.get("id").and_then(Value::as_u64) {
            Some(id) => format!("todo {action}: #{id}"),
            None => format!("todo {action}"),
        }
    }

    /// Todo calls stay compact in the transcript. Expanding reveals the
    /// structured fields and resulting checklist, not raw JSON arguments.
    pub(super) fn render_todo(&self, lines: &mut Vec<Line<'static>>) {
        if !self.state.is_expanded {
            return;
        }
        let detail_style = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);
        for key in ["action", "id", "title", "status"] {
            if let Some(value) = self.state.arguments.get(key) {
                if let Some(value) = value.as_str() {
                    lines.push(Line::from(Span::styled(
                        format!("{key}: {value}"),
                        detail_style,
                    )));
                } else if let Some(value) = value.as_u64() {
                    lines.push(Line::from(Span::styled(
                        format!("{key}: {value}"),
                        detail_style,
                    )));
                }
            }
        }
        if let Some(output) = &self.state.output {
            lines.push(Line::from(Span::styled("result", detail_style)));
            append_output_lines(
                output
                    .split_terminator('\n')
                    .map(|line| (line.to_string(), detail_style)),
                detail_style,
                lines,
                true,
            );
        }
    }
}
