//! Shared expanded input and result rows for tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::tool_card_diagnostic::wrap_diagnostic_line;
use super::{ToolCardWidget, append_output_lines};

impl<'a> ToolCardWidget<'a> {
    pub(super) fn render_call_details(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        self.render_call_arguments(lines, width);
        self.render_call_output(lines, width);
    }

    pub(super) fn render_call_arguments(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if self.state.arguments.is_null() {
            return;
        }

        let detail_style = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);
        lines.push(Line::from(Span::styled("arguments", detail_style)));

        let mut arguments = self.state.arguments.clone();
        if self.state.tool_name == "write"
            && let Some(object) = arguments.as_object_mut()
        {
            for key in ["content", "text", "value"] {
                if object.contains_key(key) {
                    object.insert(
                        key.to_string(),
                        serde_json::Value::String("[redacted]".into()),
                    );
                }
            }
        }
        if let Ok(pretty) = serde_json::to_string_pretty(&arguments) {
            for raw_line in pretty.lines() {
                for wrapped in wrap_diagnostic_line(raw_line, usize::from(width).max(1)) {
                    lines.push(Line::from(Span::styled(wrapped, detail_style)));
                }
            }
        }
    }

    pub(super) fn render_call_output(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let Some(output) = self.state.output.as_deref() else {
            return;
        };
        lines.push(Line::from(Span::styled(
            if self.state.is_error {
                "error"
            } else {
                "output"
            },
            if self.state.is_error {
                Style::default().fg(self.theme.danger)
            } else {
                Style::default()
                    .fg(self.theme.text_muted)
                    .add_modifier(Modifier::DIM)
            },
        )));
        let style = if self.state.is_error {
            Style::default().fg(self.theme.danger)
        } else {
            Style::default().fg(self.theme.text_primary)
        };
        let wrapped = output
            .split_terminator('\n')
            .flat_map(|line| wrap_diagnostic_line(line, usize::from(width).max(1)))
            .map(|line| (line, style));
        append_output_lines(
            wrapped,
            Style::default().fg(self.theme.text_muted),
            lines,
            true,
        );
    }
}
