//! Inline tool execution cards.
//!
//! [`ToolCardWidget`] renders distinct stylized cards for bash/shell commands,
//! file reads/writes, edits/patches, and subagent spawns. Each card shows a
//! title bar with a status chip (running / ok / error) and a collapsible body
//! with the command, preview, or diff output.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};
use serde_json::Value;

use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;

#[cfg(test)]
#[path = "tool_card_tests.rs"]
mod tool_card_tests;

/// State for a tool card.
#[derive(Clone, Debug)]
pub struct ToolCardState {
    /// The tool name (`bash`, `read`, `write`, `edit`, `subagent`, ...).
    pub tool_name: String,
    /// Structured tool arguments (e.g. `{"command": "..."}`).
    pub arguments: Value,
    /// Tool output, if any has been captured.
    pub output: Option<String>,
    /// Whether the tool finished with an error.
    pub is_error: bool,
    /// Whether the card body is expanded.
    pub is_expanded: bool,
}

impl Default for ToolCardState {
    fn default() -> Self {
        Self {
            tool_name: String::new(),
            arguments: Value::Null,
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }
}

impl ToolCardState {
    /// A bash/shell command card.
    pub fn bash(command: impl Into<String>) -> Self {
        Self {
            tool_name: "bash".to_string(),
            arguments: serde_json::json!({ "command": command.into() }),
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }

    /// A file read card.
    pub fn read(path: impl Into<String>) -> Self {
        Self {
            tool_name: "read".to_string(),
            arguments: serde_json::json!({ "path": path.into() }),
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }

    /// A file write card.
    pub fn write(path: impl Into<String>) -> Self {
        Self {
            tool_name: "write".to_string(),
            arguments: serde_json::json!({ "path": path.into() }),
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }

    /// An edit / patch card.
    pub fn edit(path: impl Into<String>, patch: impl Into<String>) -> Self {
        Self {
            tool_name: "edit".to_string(),
            arguments: serde_json::json!({ "path": path.into(), "patch": patch.into() }),
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }

    /// A subagent spawn card.
    pub fn subagent(agent: impl Into<String>, task: impl Into<String>) -> Self {
        Self {
            tool_name: "subagent".to_string(),
            arguments: serde_json::json!({ "agent": agent.into(), "task": task.into() }),
            output: None,
            is_error: false,
            is_expanded: false,
        }
    }

    /// Sets the tool output and returns the state for chaining.
    pub fn with_output(mut self, output: impl Into<String>) -> Self {
        self.output = Some(output.into());
        self
    }

    /// Marks the card as an error and returns the state for chaining.
    pub fn with_error(mut self) -> Self {
        self.is_error = true;
        self
    }

    /// Toggles the expanded/collapsed state of the card body.
    pub fn toggle_expand(&mut self) {
        self.is_expanded = !self.is_expanded;
    }

    /// The command string, for `bash` cards.
    pub fn command(&self) -> Option<&str> {
        self.arguments.get("command").and_then(Value::as_str)
    }

    /// The path string, for `read`/`write`/`edit` cards.
    pub fn path(&self) -> Option<&str> {
        self.arguments.get("path").and_then(Value::as_str)
    }
}

/// A single tool card widget.
pub struct ToolCardWidget<'a> {
    /// The card's mutable state.
    pub state: &'a ToolCardState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Markdown renderer used for content previews.
    pub renderer: &'a MarkdownRenderer,
}

impl<'a> ToolCardWidget<'a> {
    /// Renders the widget into lines at `width` inner columns, without an
    /// outer block. Used by [`Widget::render`] and by the transcript widget
    /// for inline rendering.
    pub fn render_lines(&self, _width: u16) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        lines.push(self.title_line());
        match self.state.tool_name.as_str() {
            "bash" => self.render_bash(&mut lines),
            "read" | "write" => self.render_file(&mut lines),
            "edit" | "patch" => self.render_diff(&mut lines),
            "subagent" => self.render_subagent(&mut lines),
            _ => self.render_generic(&mut lines),
        }
        lines
    }

    /// The title bar: status icon, tool name, and the path or command.
    ///
    /// Completed: `✓ read /path/to/file`. Running: `● read`. Error: `✗ read`.
    fn title_line(&self) -> Line<'static> {
        let (icon, icon_style, label) = if self.state.is_error {
            (
                "✗",
                self.theme.danger,
                self.state.tool_name.clone(),
            )
        } else if self.state.output.is_none() {
            (
                "●",
                self.theme.accent,
                self.state.tool_name.clone(),
            )
        } else {
            let name = self.state.tool_name.as_str();
            let arg = match name {
                "bash" => self
                    .state
                    .command()
                    .map(|command| format!(" {command}"))
                    .unwrap_or_default(),
                "read" | "write" | "edit" => self
                    .state
                    .path()
                    .map(|path| format!(" {path}"))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            ("✓", self.theme.success, format!("{name}{arg}"))
        };
        Line::from(vec![
            Span::styled(
                icon,
                Style::default()
                    .fg(icon_style)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", Style::default()),
            Span::styled(
                label,
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
        ])
    }

    /// Bash body: the `$ <command>` line and optional stdout, truncated to
    /// the first 5 output lines with a muted `... (+N more lines)` line.
    fn render_bash(&self, lines: &mut Vec<Line<'static>>) {
        let command = self.state.command().unwrap_or("");
        lines.push(Span::styled(
            format!("$ {command}"),
            Style::default().fg(self.theme.accent),
        )
        .into());
        match &self.state.output {
            Some(output) if self.state.is_expanded => {
                lines.push(Span::styled(
                    "stdout",
                    Style::default()
                        .fg(self.theme.text_muted)
                        .add_modifier(Modifier::BOLD),
                )
                .into());
                append_output_lines(
                    output.split('\n').map(|line| {
                        (line.to_string(), Style::default().fg(self.theme.text_primary))
                    }),
                    Style::default().fg(self.theme.text_muted),
                    lines,
                );
            }
            Some(_) => {
                lines.push(Span::styled(
                    "... output hidden (expand to view)",
                    Style::default().fg(self.theme.text_muted),
                )
                .into());
            }
            None => {}
        }
    }

    /// File read/write body: path plus optional content preview, truncated
    /// to the first 5 content lines with a muted `... (+N more lines)` line.
    fn render_file(&self, lines: &mut Vec<Line<'static>>) {
        let verb = if self.state.tool_name == "read" { "Read" } else { "Write" };
        let path = self.state.path().unwrap_or("");
        lines.push(Span::styled(
            format!("{verb} {path}"),
            Style::default().fg(self.theme.text_primary),
        )
        .into());
        match &self.state.output {
            Some(output) if self.state.is_expanded => {
                lines.push(Span::styled(
                    "content",
                    Style::default()
                        .fg(self.theme.text_muted)
                        .add_modifier(Modifier::BOLD),
                )
                .into());
                append_output_lines(
                    output.split('\n').map(|line| {
                        (line.to_string(), Style::default().fg(self.theme.text_primary))
                    }),
                    Style::default().fg(self.theme.text_muted),
                    lines,
                );
            }
            Some(_) => {
                lines.push(Span::styled(
                    "... content hidden (expand to view)",
                    Style::default().fg(self.theme.text_muted),
                )
                .into());
            }
            None => {}
        }
    }

    /// Edit / patch body: unified diff with `-` red and `+` green lines,
    /// truncated to the first 5 lines with a muted `... (+N more lines)` line.
    fn render_diff(&self, lines: &mut Vec<Line<'static>>) {
        let patch = self.state.output.as_deref().unwrap_or("");
        append_output_lines(
            patch.split('\n').map(|patch_line| {
                let style = if patch_line.starts_with('+') {
                    self.theme.success
                } else if patch_line.starts_with('-') {
                    self.theme.danger
                } else {
                    self.theme.text_primary
                };
                (
                    patch_line.to_string(),
                    Style::default().fg(style),
                )
            }),
            Style::default().fg(self.theme.text_muted),
            lines,
        );
    }

    /// Subagent body: agent name and task.
    fn render_subagent(&self, lines: &mut Vec<Line<'static>>) {
        let agent = self
            .state
            .arguments
            .get("agent")
            .and_then(Value::as_str)
            .unwrap_or("agent");
        let task = self
            .state
            .arguments
            .get("task")
            .and_then(Value::as_str)
            .unwrap_or("");
        lines.push(Span::styled(
            agent.to_string(),
            Style::default().fg(self.theme.accent).add_modifier(Modifier::BOLD),
        )
        .into());
        if !task.is_empty() {
            lines.push(Span::styled(
                format!("  {task}"),
                Style::default().fg(self.theme.text_primary),
            )
            .into());
        }
    }

    /// Fallback body for unknown tools: pretty-printed arguments.
    fn render_generic(&self, lines: &mut Vec<Line<'static>>) {
        if let Ok(pretty) = serde_json::to_string_pretty(&self.state.arguments) {
            for line in pretty.split('\n') {
                lines.push(Span::styled(
                    line.to_string(),
                    Style::default().fg(self.theme.text_muted),
                )
                .into());
            }
        }
    }
}

/// Appends output lines to `lines`, truncating to the first 5 lines and
/// appending a muted `... (+N more lines)` line when output is longer.
fn append_output_lines<I>(
    lines_iter: I,
    muted_style: Style,
    lines: &mut Vec<Line<'static>>,
) where
    I: Iterator<Item = (String, Style)>,
{
    let items: Vec<(String, Style)> = lines_iter.collect();
    let total = items.len();
    for (line, style) in items.into_iter().take(5) {
        lines.push(Line::from(Span::styled(line, style)));
    }
    if total > 5 {
        lines.push(Line::from(Span::styled(
            format!("... (+{} more lines)", total - 5),
            muted_style,
        )));
    }
}

impl<'a> Widget for ToolCardWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(if self.state.is_error {
                self.theme.danger
            } else {
                self.theme.border
            });
        let inner_width = area.width.saturating_sub(2);
        let lines = self.render_lines(inner_width);
        Paragraph::new(Text::from(lines))
            .block(block)
            .render(area, buf);
    }
}

