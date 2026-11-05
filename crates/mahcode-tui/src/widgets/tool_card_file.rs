//! File read and write result rendering for tool cards.

use ratatui::buffer::CellWidth;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use super::ToolCardWidget;
use super::tool_card_diagnostic::render_error_diagnostic;

impl<'a> ToolCardWidget<'a> {
    /// Reads keep contents behind an explicit click. Writes show their new
    /// contents immediately in a file-shaped card.
    pub(super) fn render_file(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if self.state.tool_name == "write" {
            if self.state.is_error {
                self.render_file_error(lines, width);
            } else {
                self.render_write_card(lines, width);
            }
            return;
        }
        if self.state.is_expanded {
            self.render_call_details(lines, width);
        }
    }

    fn render_write_card(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let width = usize::from(width).max(1);
        let panel = Style::default().bg(Color::Rgb(20, 20, 20));
        let path = self.state.path().unwrap_or("");
        let title = format!("  ← Write {path}");
        let title = super::truncate_to(&title, width);
        let title_width = usize::from(title.cell_width());
        lines.push(Line::from(vec![
            Span::styled(
                title.clone(),
                Style::default()
                    .fg(self.theme.text_muted)
                    .bg(Color::Rgb(20, 20, 20)),
            ),
            Span::styled(" ".repeat(width.saturating_sub(title_width)), panel),
        ]));
        lines.push(Line::from(Span::styled(" ".repeat(width), panel)));

        let Some(content) = ["content", "text", "value"].iter().find_map(|key| {
            self.state
                .arguments
                .get(key)
                .and_then(serde_json::Value::as_str)
        }) else {
            return;
        };
        let number_width = content.lines().count().max(1).to_string().len();
        let mut number = 1usize;
        for raw_line in content.split('\n') {
            let numbered_prefix = format!("  {number:>number_width$} + ");
            let numbered_width = usize::from(numbered_prefix.cell_width());
            let prefix = if width < numbered_width.saturating_add(2) {
                String::new()
            } else {
                numbered_prefix
            };
            let prefix_width = usize::from(prefix.cell_width());
            let available = width.saturating_sub(prefix_width).max(1);
            let chunks = super::wrap_source_line(raw_line, available);
            let mut first = true;
            for chunk in chunks {
                let (gutter, style) = if first {
                    (
                        prefix.clone(),
                        Style::default()
                            .fg(Color::Rgb(130, 195, 135))
                            .bg(Color::Rgb(18, 42, 22)),
                    )
                } else {
                    (
                        " ".repeat(prefix_width),
                        Style::default()
                            .fg(self.theme.text_muted)
                            .bg(Color::Rgb(20, 20, 20)),
                    )
                };
                let padding = available.saturating_sub(usize::from(chunk.cell_width()));
                lines.push(Line::from(vec![
                    Span::styled(gutter, style),
                    Span::styled(
                        format!("{chunk}{}", " ".repeat(padding)),
                        Style::default()
                            .fg(Color::Rgb(220, 255, 225))
                            .bg(Color::Rgb(20, 50, 20)),
                    ),
                ]));
                first = false;
            }
            number += 1;
        }
        lines.push(Line::from(Span::styled(" ".repeat(width), panel)));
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
