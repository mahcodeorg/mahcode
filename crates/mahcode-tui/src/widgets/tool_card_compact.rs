//! Shared compact-call title and expanded detail rendering.

use super::tool_card_diagnostic::render_error_diagnostic;
use super::{ToolCardState, ToolCardWidget};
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
        "grep" => (
            "search",
            state
                .arguments
                .get("pattern")
                .or_else(|| state.arguments.get("query"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("text"),
        ),
        "question" => (
            "ask",
            state
                .arguments
                .get("question")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("user"),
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
        render_error_diagnostic(
            widget.state.output.as_deref(),
            usize::from(width).max(1),
            error_style,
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
