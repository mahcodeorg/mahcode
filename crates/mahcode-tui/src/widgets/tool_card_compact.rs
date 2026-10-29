//! Shared compact-call title and expanded detail rendering.

use super::tool_card_diagnostic::wrap_diagnostic_line;
use super::{ToolCardState, ToolCardWidget, append_output_lines};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

pub(super) fn summary(tool: &str, action: &str, subject: &str) -> String {
    format!("{tool} · {action} · {subject}")
}

pub(super) fn title(state: &ToolCardState) -> String {
    let tool = state.tool_name.as_str();
    let (action, subject) = match tool {
        "skill" => (
            state
                .arguments
                .get("action")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("use"),
            state
                .arguments
                .get("name")
                .or_else(|| state.arguments.get("skill"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("skill"),
        ),
        "agents" => state
            .arguments
            .get("pattern")
            .and_then(serde_json::Value::as_str)
            .map_or_else(
                || {
                    (
                        "search",
                        state
                            .arguments
                            .get("query")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("all"),
                    )
                },
                |pattern| ("glob", pattern),
            ),
        "glob" => (
            "search",
            state
                .arguments
                .get("pattern")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("files"),
        ),
        _ => ("use", tool),
    };
    summary(tool, action, subject)
}

pub(super) fn render_details(
    widget: &ToolCardWidget<'_>,
    lines: &mut Vec<Line<'static>>,
    width: u16,
) {
    if widget.state.is_error {
        let error_style = Style::default().fg(widget.theme.danger);
        lines.push(Line::from(Span::styled("error", error_style)));
        let wrapped = widget
            .state
            .output
            .as_deref()
            .unwrap_or("No diagnostic was provided.")
            .split_terminator('\n')
            .flat_map(|line| wrap_diagnostic_line(line, usize::from(width).max(1)))
            .map(|line| (line, error_style));
        append_output_lines(
            wrapped,
            Style::default().fg(widget.theme.text_muted),
            lines,
            widget.state.is_expanded,
        );
        return;
    }
    if !widget.state.is_expanded {
        return;
    }
    let detail_style = Style::default()
        .fg(widget.theme.text_muted)
        .add_modifier(Modifier::DIM);
    if !widget.state.arguments.is_null()
        && let Ok(pretty) = serde_json::to_string_pretty(&widget.state.arguments)
    {
        for line in pretty.lines() {
            lines.push(Line::from(Span::styled(line.to_string(), detail_style)));
        }
    }
    if let Some(output) = &widget.state.output {
        if !widget.state.arguments.is_null() {
            lines.push(Line::from(""));
        }
        for line in output.lines() {
            lines.push(Line::from(Span::styled(line.to_string(), detail_style)));
        }
    }
}

impl<'a> ToolCardWidget<'a> {
    pub(super) fn render_compact_details(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        render_details(self, lines, width);
    }
}
