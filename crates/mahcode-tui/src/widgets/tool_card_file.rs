//! File read and write result rendering for tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::tool_card_diagnostic::wrap_diagnostic_line;
use super::{ToolCardWidget, append_output_lines};

impl<'a> ToolCardWidget<'a> {
    /// Reads keep contents behind an explicit click. Writes never echo
    /// successful file contents; expanded failures reveal their diagnostic.
    pub(super) fn render_file(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if self.state.tool_name == "write" {
            if self.state.is_error {
                self.render_file_error(lines, width);
            }
            return;
        }
        if self.state.is_error {
            self.render_file_error(lines, width);
            return;
        }
        if !self.state.is_expanded {
            return;
        }
        if let Some(path) = self.state.path() {
            lines.push(
                Span::styled(
                    format!("path: {path}"),
                    Style::default()
                        .fg(self.theme.text_muted)
                        .add_modifier(Modifier::DIM),
                )
                .into(),
            );
        }
        if let Some(output) = &self.state.output {
            lines.push(
                Span::styled(
                    "content",
                    Style::default()
                        .fg(self.theme.text_muted)
                        .add_modifier(Modifier::BOLD),
                )
                .into(),
            );
            append_output_lines(
                output.split_terminator('\n').map(|line| {
                    (
                        line.to_string(),
                        Style::default().fg(self.theme.text_primary),
                    )
                }),
                Style::default().fg(self.theme.text_muted),
                lines,
                true,
            );
        }
    }

    fn render_file_error(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let error_style = Style::default().fg(self.theme.danger);
        lines.push(Line::from(Span::styled("error", error_style)));
        let available_width = usize::from(width).max(1);
        let wrapped = self
            .state
            .output
            .as_deref()
            .unwrap_or("No diagnostic was provided.")
            .split_terminator('\n')
            .flat_map(|line| wrap_diagnostic_line(line, available_width))
            .map(|line| (line, error_style));
        let muted_style = Style::default().fg(self.theme.text_muted);
        append_output_lines(wrapped, muted_style, lines, self.state.is_expanded);
    }
}
