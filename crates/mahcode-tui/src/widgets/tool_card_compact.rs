//! Shared compact-call title and expanded detail rendering.

use super::tool_card_diagnostic::render_error_diagnostic;
use super::{CellWidth, ToolCardState, ToolCardWidget};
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
        "session_migration" => {
            let from = state
                .arguments
                .get("from")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("previous");
            let to = state
                .arguments
                .get("to")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("next");
            return summary("session_migration", "migrate", &format!("{from} → {to}"));
        }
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

/// Truncate `(head, detail)` together so `"{head} {detail}"` fits within `available` terminal cells.
pub(super) fn fit_title_parts(head: &str, detail: &str, available: usize) -> (String, String) {
    if available == 0 {
        return (String::new(), String::new());
    }
    if detail.is_empty() {
        let h = if usize::from(head.cell_width()) > available {
            let mut s = super::truncate_to(head, available.saturating_sub(1));
            s.push('…');
            s
        } else {
            head.to_string()
        };
        return (h, String::new());
    }
    let head_w = usize::from(head.cell_width());
    if head_w >= available {
        let mut s = super::truncate_to(head, available.saturating_sub(1));
        s.push('…');
        return (s, String::new());
    }
    let detail_budget = available.saturating_sub(head_w + 1);
    if detail_budget == 0 {
        return (head.to_string(), String::new());
    }
    let d = if usize::from(detail.cell_width()) > detail_budget {
        let mut s = super::truncate_to(detail, detail_budget.saturating_sub(1));
        s.push('…');
        s
    } else {
        detail.to_string()
    };
    (head.to_string(), d)
}

/// Produce a single-line summary for generic/MCP/schedule tool arguments.
pub(super) fn summarize_generic_args(name: &str, args: &serde_json::Value) -> String {
    let Some(obj) = args.as_object() else {
        return args
            .as_str()
            .map(super::single_line)
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
    };
    if obj.is_empty() {
        return String::new();
    }
    if name == "call_mcp_tool" {
        let server = obj
            .get("ServerName")
            .or_else(|| obj.get("server"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let tool = obj
            .get("ToolName")
            .or_else(|| obj.get("tool"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let target = match (server.is_empty(), tool.is_empty()) {
            (false, false) => format!("{server}/{tool}"),
            (false, true) => server.to_string(),
            (true, false) => tool.to_string(),
            (true, true) => String::new(),
        };
        if !target.is_empty() {
            let inner = obj
                .get("Arguments")
                .or_else(|| obj.get("arguments"))
                .map(|v| summarize_generic_args("", v))
                .unwrap_or_default();
            return if inner.is_empty() {
                target
            } else {
                format!("{target} · {inner}")
            };
        }
    }
    const SUMMARY_KEYS: &[&str] = &[
        "Prompt",
        "prompt",
        "command",
        "file_path",
        "path",
        "filePath",
        "pattern",
        "query",
        "url",
        "description",
        "question",
        "agent",
        "name",
        "title",
        "action",
        "CronExpression",
        "session_id",
        "id",
    ];
    for key in SUMMARY_KEYS {
        if let Some(val) = obj.get(*key).and_then(serde_json::Value::as_str) {
            let trimmed = super::single_line(val);
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    if let Some(first) = obj.values().find_map(serde_json::Value::as_str) {
        let trimmed = super::single_line(first);
        if !trimmed.is_empty() {
            return trimmed;
        }
    }
    serde_json::to_string(obj)
        .map(|s| super::single_line(&s))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tool_card_compact_tests.rs"]
mod tests;
