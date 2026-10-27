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

    /// The status chip text: `✗ 1` on error, `✓ 0` when output was
    /// captured, `⟳` while running.
    pub fn status_chip_text(&self) -> &'static str {
        if self.is_error {
            "✗ 1"
        } else if self.output.is_some() {
            "✓ 0"
        } else {
            "⟳"
        }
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
    pub fn render_lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        lines.push(self.title_line(width));
        match self.state.tool_name.as_str() {
            "bash" => self.render_bash(&mut lines),
            "read" | "write" => self.render_file(&mut lines),
            "edit" | "patch" => self.render_diff(&mut lines),
            "subagent" => self.render_subagent(&mut lines),
            _ => self.render_generic(&mut lines),
        }
        lines
    }

    /// The title bar: icon, tool name, and right-aligned status chip.
    fn title_line(&self, width: u16) -> Line<'static> {
        let icon = match self.state.tool_name.as_str() {
            "bash" => "$",
            "read" => "r",
            "write" => "w",
            "edit" => "e",
            "subagent" => "s",
            _ => "?",
        };
        let name = self.state.tool_name.as_str();
        let mut spans: Vec<Span<'static>> = Vec::new();
        spans.push(Span::styled(
            format!("{icon} {name}"),
            Style::default()
                .fg(self.theme.text_primary)
                .add_modifier(Modifier::BOLD),
        ));
        let used = icon.chars().count() + 1 + name.chars().count();
        let chip = self.state.status_chip_text();
        let chip_cells = chip.chars().count();
        let chip_style = Style::default().fg(if self.state.is_error {
            self.theme.danger
        } else if self.state.output.is_some() {
            self.theme.success
        } else {
            self.theme.accent
        });
        let remaining = width.saturating_sub(used as u16 + 2).saturating_sub(chip_cells as u16);
        if remaining > 0 {
            spans.push(Span::raw(" ".repeat(remaining as usize)));
        }
        spans.push(Span::styled(chip, chip_style.add_modifier(Modifier::BOLD)));
        Line::from(spans)
    }

    /// Bash body: the `$ <command>` line and optional stdout.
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
                for output_line in output.split('\n') {
                    lines.push(Line::from(Span::raw(output_line.to_string())));
                }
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

    /// File read/write body: path plus optional content preview.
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
                for output_line in output.split('\n') {
                    lines.push(Line::from(Span::raw(output_line.to_string())));
                }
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

    /// Edit / patch body: unified diff with `-` red and `+` green lines.
    fn render_diff(&self, lines: &mut Vec<Line<'static>>) {
        let patch = self.state.output.as_deref().unwrap_or("");
        for patch_line in patch.split('\n') {
            let style = if patch_line.starts_with('+') {
                self.theme.success
            } else if patch_line.starts_with('-') {
                self.theme.danger
            } else {
                self.theme.text_primary
            };
            lines.push(Span::styled(patch_line.to_string(), style).into());
        }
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

