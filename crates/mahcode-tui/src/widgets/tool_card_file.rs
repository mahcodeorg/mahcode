//! File read and write result rendering for tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::ToolCardWidget;
use super::tool_card_diagnostic::render_error_diagnostic;

impl<'a> ToolCardWidget<'a> {
    /// Reads keep contents behind an explicit click. Writes never echo
    /// successful file contents; expanded failures reveal their diagnostic.
    pub(super) fn render_file(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if self.state.tool_name == "write" {
            if self.state.is_error {
                self.render_file_error(lines, width);
            } else if self.state.is_expanded {
                let detail_style = Style::default()
                    .fg(self.theme.text_muted)
                    .add_modifier(Modifier::DIM);
                if let Some(path) = self.state.path() {
                    lines.push(Line::from(Span::styled(
                        format!("path: {path}"),
                        detail_style,
                    )));
                }
                if ["content", "text", "value"]
                    .iter()
                    .any(|key| self.state.arguments.get(key).is_some())
                {
                    lines.push(Line::from(Span::styled(
                        "content: [redacted]",
                        detail_style,
                    )));
                }
                if self.state.output.is_some() {
                    lines.push(Line::from(Span::styled(
                        "write output: [hidden]",
                        detail_style,
                    )));
                }
            }
            return;
        }
        if self.state.is_expanded {
            self.render_call_details(lines, width);
        }
    }

    fn render_file_error(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let error_style = Style::default().fg(self.theme.danger);
        let available_width = usize::from(width).max(1);
        let muted_style = Style::default().fg(self.theme.text_muted);
        render_error_diagnostic(
            self.state.output.as_deref(),
            available_width,
            error_style,
            muted_style,
            lines,
            self.state.is_expanded,
        );
    }
}
