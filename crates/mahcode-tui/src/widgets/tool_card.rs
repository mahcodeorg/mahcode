//! Inline tool execution cards.
//!
//! [`ToolCardWidget`] renders distinct stylized cards for bash/shell commands,
//! file reads/writes, edits/patches, and subagent spawns. Each card shows a
//! title bar with a status chip (running / ok / error) and a collapsible body
//! with the command, preview, or diff output.

use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Widget};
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
    /// Whether the tool has finished running (`true` once its
    /// `ToolCompleted` event arrived, even when no output was captured).
    pub completed: bool,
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
            completed: false,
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
            completed: false,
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
            completed: false,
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
            completed: false,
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
            completed: false,
            is_expanded: false,
        }
    }

    /// A subagent spawn card: renders as the OpenCode delegation header
    /// `⚡ <agent> — <task>` while running and `✓ <agent> — <task>` once the
    /// child subagent completes.
    pub fn subagent(agent: impl Into<String>, task: impl Into<String>) -> Self {
        Self {
            tool_name: "subagent".to_string(),
            arguments: serde_json::json!({ "agent": agent.into(), "task": task.into() }),
            output: None,
            is_error: false,
            completed: false,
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

    /// The command string, for `bash`/`shell` cards. Reads `command` and
    /// falls back to `cmd`.
    pub fn command(&self) -> Option<&str> {
        self.arguments
            .get("command")
            .or_else(|| self.arguments.get("cmd"))
            .and_then(Value::as_str)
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
    pub fn render_lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        lines.push(self.title_line());
        match self.state.tool_name.as_str() {
            "bash" | "shell" => self.render_bash(&mut lines),
            "read" | "write" => self.render_file(&mut lines),
            "edit" | "patch" => self.render_diff(&mut lines, width),
            "subagent" => self.render_subagent(&mut lines),
            _ => self.render_generic(&mut lines),
        }
        lines
    }

    /// The title bar: one clean row — status icon, tool name, and the path or
    /// command. Never renders a duplicate body row under the title.
    ///
    /// Completed: `✓ read /path/to/file`. Running: `● read /path/to/file`.
    /// Error: `✗ read /path/to/file`. Bash: `✓ bash <command>` / `● bash <command>`.
    /// Subagent: `⚡ <agent> — <task>` running / `✓ <agent> — <task>` done /
    /// `✗ <agent> — <task>` failed.
    fn title_line(&self) -> Line<'static> {
        let name = self.state.tool_name.as_str();
        let (icon, icon_style) = if self.state.is_error {
            ("✗", self.theme.danger)
        } else if self.state.completed || self.state.output.is_some() {
            ("✓", self.theme.success)
        } else if name == "subagent" {
            ("⚡", self.theme.warning)
        } else {
            ("●", self.theme.accent)
        };
        let label = match name {
            "bash" | "shell" => format!(
                "{name} {}",
                self.state
                    .command()
                    .map(|command| command.to_string())
                    .unwrap_or_default()
            ),
            "read" | "write" | "edit" | "patch" => format!(
                "{name} {}",
                self.state.path().map(|path| path.to_string()).unwrap_or_default()
            ),
            "subagent" => {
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
                format!("{agent} — {task}")
            }
            _ => name.to_string(),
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

    /// Bash body: optional stdout, truncated to the first 5 output lines with
    /// a muted `... (+N more lines)` line. The command itself is only shown
    /// in the single-line title (`✓ bash <command>`), never repeated here.
    fn render_bash(&self, lines: &mut Vec<Line<'static>>) {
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

    /// File read/write body: optional content preview, truncated to the
    /// first 5 content lines with a muted `... (+N more lines)` line. The
    /// path is only shown in the single-line title (`✓ read <path>`), never
    /// repeated as a `Read <path>` / `Write <path>` body row.
    fn render_file(&self, lines: &mut Vec<Line<'static>>) {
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

    /// Edit / patch body: a unified diff with a dim line-number gutter and
    /// full-width dark green / dark red backgrounds for additions and
    /// deletions. Diffs are truncated to the first 8 visible lines with a
    /// muted `... (+N more lines)` indicator.
    ///
    /// For `edit` tools, the actual modified text is often passed in arguments
    /// (`old_string` and `new_string`). If these are present, a unified diff
    /// is constructed directly from them so the user sees the real changes.
    fn render_diff(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let synthesized_diff;
        let patch_source = if let (Some(old_str), Some(new_str)) = (
            self.state.arguments.get("old_string").and_then(Value::as_str),
            self.state.arguments.get("new_string").and_then(Value::as_str),
        ) {
            let mut diff_lines = Vec::new();
            for line in old_str.lines() {
                diff_lines.push(format!("-{line}"));
            }
            for line in new_str.lines() {
                diff_lines.push(format!("+{line}"));
            }
            synthesized_diff = diff_lines.join("\n");
            &synthesized_diff
        } else if let Some(patch_arg) = self
            .state
            .arguments
            .get("patch")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        {
            patch_arg
        } else {
            self.state.output.as_deref().unwrap_or("")
        };

        let mut patch_lines: Vec<&str> = patch_source.split('\n').collect();
        while patch_lines.last().is_some_and(|line| line.is_empty()) {
            patch_lines.pop();
        }

        let total = patch_lines.len();
        let mut old_line: u32 = 1;
        let mut new_line: u32 = 1;
        let added_bg = Style::default()
            .bg(Color::Rgb(20, 50, 20))
            .fg(Color::Rgb(0, 255, 0));
        let removed_bg = Style::default()
            .bg(Color::Rgb(50, 20, 20))
            .fg(Color::Rgb(255, 0, 0));
        let dim = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);

        for (emitted, raw) in patch_lines.iter().enumerate() {
            if emitted >= 8 {
                break;
            }

            // Unified diff lines carry a one-character prefix: `+` added,
            // `-` removed, ` ` context. Anything else is treated as context.
            let (kind, text) = match raw.as_bytes().first() {
                Some(b'+') => ('+', &raw[1..]),
                Some(b'-') => ('-', &raw[1..]),
                Some(b' ') => (' ', &raw[1..]),
                _ => (' ', *raw),
            };

            let (gutter, style) = match kind {
                '+' => {
                    let gutter = format!("{new_line:>4} +");
                    new_line += 1;
                    (gutter, added_bg)
                }
                '-' => {
                    let gutter = format!("{old_line:>4} -");
                    old_line += 1;
                    (gutter, removed_bg)
                }
                ' ' => {
                    let gutter = if old_line == new_line {
                        format!("{old_line:>4}")
                    } else {
                        format!("{old_line:>4},{new_line:<4}")
                    };
                    old_line += 1;
                    new_line += 1;
                    (gutter, Style::default().fg(self.theme.text_primary))
                }
                _ => unreachable!(),
            };

            let gutter_len = gutter.chars().count();
            let avail = width.saturating_sub(gutter_len as u16) as usize;
            let piece = truncate_to(text, avail);
            let padded = format!("{piece:<avail$}", avail = avail.saturating_sub(piece.len()));
            lines.push(Line::from(vec![
                Span::styled(gutter, dim),
                Span::styled(padded, style),
            ]));
        }

        if total > 8 {
            lines.push(Line::from(Span::styled(
                format!("... (+{} more lines)", total - 8),
                dim,
            )));
        }
    }

    /// Subagent body: intentionally empty — the title bar already carries the
    /// full `⚡ <agent> — <task>` / `✓ <agent> — <task>` header, so there is
    /// nothing to repeat under it.
    fn render_subagent(&self, _lines: &mut Vec<Line<'static>>) {}

    /// Fallback body for unknown tools: pretty-printed arguments.
    ///
    /// `null` arguments (or anything that fails to serialize) render nothing
    /// instead of a raw `"null"` line.
    fn render_generic(&self, lines: &mut Vec<Line<'static>>) {
        if self.state.arguments.is_null() {
            return;
        }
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

/// Truncates `text` to at most `width` columns, always cutting on a character
/// boundary so multi-byte characters are never split.
fn truncate_to(text: &str, width: usize) -> String {
    text.char_indices()
        .nth(width)
        .map_or_else(|| text.to_string(), |(byte_idx, _)| text[..byte_idx].to_string())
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
        let inner = block.inner(area);
        block.render(area, buf);

        // Renders every line at the inner left edge and extends the trailing
        // style to the inner edge so full-width backgrounds (diff added /
        // removed lines) run to the card border. Ratatui's `Paragraph` trims
        // trailing whitespace, which would otherwise cut colored diff lines
        // short.
        let mut y = inner.top();
        for line in lines.iter() {
            if y >= inner.bottom() {
                break;
            }
            let mut x = inner.left();
            let mut last_style = Style::default();
            for ratatui::text::StyledGrapheme { symbol, style } in
                line.styled_graphemes(Style::default())
            {
                let width = symbol.cell_width();
                if width == 0 {
                    continue;
                }
                buf[(x, y)].set_symbol(symbol).set_style(style);
                last_style = style;
                x = x.saturating_add(width);
            }
            while x < inner.right() {
                buf[(x, y)].set_symbol(" ").set_style(last_style);
                x += 1;
            }
            y += 1;
        }
    }
}

