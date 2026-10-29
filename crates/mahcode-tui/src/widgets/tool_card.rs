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

    /// The agent name for `subagent` / `spawn_agent` cards.
    pub fn subagent_name(&self) -> &str {
        self.arguments
            .get("name")
            .or_else(|| self.arguments.get("agent"))
            .or_else(|| self.arguments.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("agent")
    }

    /// The task/prompt string for `subagent` / `spawn_agent` cards.
    pub fn subagent_prompt(&self) -> Option<&str> {
        self.arguments
            .get("prompt")
            .or_else(|| self.arguments.get("task"))
            .and_then(Value::as_str)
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
        if matches!(self.state.tool_name.as_str(), "edit" | "patch") && width >= 84 {
            self.render_opencode_edit_block(&mut lines, width);
            return lines;
        }
        if matches!(self.state.tool_name.as_str(), "subagent" | "spawn_agent") {
            self.render_subagent_block(&mut lines, width);
            return lines;
        }
        lines.push(self.title_line());
        match self.state.tool_name.as_str() {
            "bash" | "shell" => self.render_bash(&mut lines),
            "read" | "write" => self.render_file(&mut lines),
            "edit" | "patch" => self.render_diff(&mut lines, width),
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
        } else if matches!(name, "subagent" | "spawn_agent") {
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
                self.state
                    .path()
                    .map(|path| path.to_string())
                    .unwrap_or_default()
            ),
            "subagent" | "spawn_agent" => {
                let agent = self
                    .state
                    .arguments
                    .get("name")
                    .or_else(|| self.state.arguments.get("agent"))
                    .or_else(|| self.state.arguments.get("path"))
                    .and_then(Value::as_str)
                    .unwrap_or("agent");
                let task = self
                    .state
                    .arguments
                    .get("prompt")
                    .or_else(|| self.state.arguments.get("task"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                format!("{agent} — {task}")
            }
            _ => name.to_string(),
        };
        Line::from(vec![
            Span::styled(
                icon,
                Style::default().fg(icon_style).add_modifier(Modifier::BOLD),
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
        if let Some(output) = &self.state.output {
            lines.push(
                Span::styled(
                    "stdout",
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
                self.state.is_expanded,
            );
        }
    }

    /// File read/write body: optional content preview, truncated to the
    /// first 5 content lines with a muted `... (+N more lines)` line. The
    /// path is only shown in the single-line title (`✓ read <path>`), never
    /// repeated as a `Read <path>` / `Write <path>` body row.
    fn render_file(&self, lines: &mut Vec<Line<'static>>) {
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
                self.state.is_expanded,
            );
        }
    }

    /// Collects normalized `(kind, text)` diff lines along with `(old_start, new_start)`
    /// 1-based starting line numbers.
    fn collect_diff_entries(&self) -> (u32, u32, Vec<(char, String)>) {
        if let (Some(old_str), Some(new_str)) = (
            self.state
                .arguments
                .get("old_string")
                .and_then(Value::as_str),
            self.state
                .arguments
                .get("new_string")
                .and_then(Value::as_str),
        ) {
            return compute_contextual_diff(self.state.path(), old_str, new_str);
        }

        let patch_source = if let Some(patch_arg) = self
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

        let mut raw_lines: Vec<&str> = patch_source.split('\n').collect();
        while raw_lines.last().is_some_and(|line| line.is_empty()) {
            raw_lines.pop();
        }

        let mut old_start = 1u32;
        let mut new_start = 1u32;
        let mut entries = Vec::with_capacity(raw_lines.len());
        for raw in raw_lines {
            if raw.starts_with("@@") {
                if let Some((o, n)) = parse_hunk_header(raw) {
                    old_start = o;
                    new_start = n;
                }
                continue;
            }
            if raw.starts_with("--- ") || raw.starts_with("+++ ") {
                continue;
            }
            let (kind, text) = match raw.as_bytes().first() {
                Some(b'+') => ('+', &raw[1..]),
                Some(b'-') => ('-', &raw[1..]),
                Some(b' ') => (' ', &raw[1..]),
                _ => (' ', raw),
            };
            entries.push((kind, text.to_string()));
        }
        (old_start, new_start, entries)
    }

    /// Renders an OpenCode-style `BlockTool` (`← Edit <path>`) with a `#141414`
    /// surface background, 1-row top/bottom padding, 1-row header gap, and a
    /// side-by-side split diff view.
    fn render_opencode_edit_block(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let w = width as usize;
        let panel_bg = Color::Rgb(20, 20, 20);
        let panel_style = Style::default().bg(panel_bg);
        let blank_panel_line = || Line::from(Span::styled(" ".repeat(w), panel_style));

        // 1-row top padding
        lines.push(blank_panel_line());

        // Header row: `  ← Edit <path>` (or `  ✗ Edit <path>` on error)
        let path = self.state.path().unwrap_or("");
        let tool_title = if self.state.tool_name == "patch" {
            format!("  ← Patch {path}")
        } else if self.state.is_error {
            format!("  ✗ Edit {path}")
        } else {
            format!("  ← Edit {path}")
        };
        let header_fg = if self.state.is_error {
            self.theme.danger
        } else {
            self.theme.text_muted
        };
        let header_piece = truncate_to(&tool_title, w);
        let header_pad = w.saturating_sub(header_piece.chars().count());
        lines.push(Line::from(vec![
            Span::styled(header_piece, Style::default().fg(header_fg).bg(panel_bg)),
            Span::styled(" ".repeat(header_pad), panel_style),
        ]));

        // 1-row gap below header before diff rows
        lines.push(blank_panel_line());

        let (mut old_line, mut new_line, entries) = self.collect_diff_entries();
        let split_rows = build_split_diff_rows(&entries, &mut old_line, &mut new_line);
        let max_rows = if self.state.is_expanded {
            usize::MAX
        } else {
            5
        };
        let total = split_rows.len();

        let left_w = w / 2;
        let right_w = w.saturating_sub(left_w);

        let ctx_num_style = Style::default().fg(self.theme.text_muted).bg(panel_bg);
        let ctx_text_style = Style::default().fg(self.theme.text_primary).bg(panel_bg);
        let rem_num_style = Style::default()
            .fg(Color::Rgb(200, 120, 120))
            .bg(Color::Rgb(42, 18, 20));
        let rem_text_style = Style::default()
            .fg(Color::Rgb(255, 200, 200))
            .bg(Color::Rgb(50, 20, 20));
        let add_num_style = Style::default()
            .fg(Color::Rgb(130, 195, 135))
            .bg(Color::Rgb(18, 42, 22));
        let add_text_style = Style::default()
            .fg(Color::Rgb(220, 255, 225))
            .bg(Color::Rgb(20, 50, 20));

        for (left, right) in split_rows.into_iter().take(max_rows) {
            let mut row_spans: Vec<Span<'static>> = Vec::with_capacity(4);
            // Left half (`left_w` columns)
            match left {
                Some((ln, '-', text)) => {
                    let gutter = format!("  {ln:>2} ");
                    let g_len = gutter.chars().count();
                    let body_avail = left_w.saturating_sub(g_len);
                    let body = format!("- {text}");
                    let piece = truncate_to(&body, body_avail);
                    let pad = body_avail.saturating_sub(piece.chars().count());
                    row_spans.push(Span::styled(gutter, rem_num_style));
                    row_spans.push(Span::styled(
                        format!("{piece}{}", " ".repeat(pad)),
                        rem_text_style,
                    ));
                }
                Some((ln, _, text)) => {
                    let gutter = format!("  {ln:>2}   ");
                    let g_len = gutter.chars().count();
                    let body_avail = left_w.saturating_sub(g_len);
                    let piece = truncate_to(&text, body_avail);
                    let pad = body_avail.saturating_sub(piece.chars().count());
                    row_spans.push(Span::styled(gutter, ctx_num_style));
                    row_spans.push(Span::styled(
                        format!("{piece}{}", " ".repeat(pad)),
                        ctx_text_style,
                    ));
                }
                None => {
                    row_spans.push(Span::styled(" ".repeat(left_w), panel_style));
                }
            }

            // Right half (`right_w` columns)
            match right {
                Some((ln, '+', text)) => {
                    let gutter = format!(" {ln:>2} ");
                    let g_len = gutter.chars().count();
                    let body_avail = right_w.saturating_sub(g_len);
                    let body = format!("+ {text}");
                    let piece = truncate_to(&body, body_avail);
                    let pad = body_avail.saturating_sub(piece.chars().count());
                    row_spans.push(Span::styled(gutter, add_num_style));
                    row_spans.push(Span::styled(
                        format!("{piece}{}", " ".repeat(pad)),
                        add_text_style,
                    ));
                }
                Some((ln, _, text)) => {
                    let gutter = format!(" {ln:>2}   ");
                    let g_len = gutter.chars().count();
                    let body_avail = right_w.saturating_sub(g_len);
                    let piece = truncate_to(&text, body_avail);
                    let pad = body_avail.saturating_sub(piece.chars().count());
                    row_spans.push(Span::styled(gutter, ctx_num_style));
                    row_spans.push(Span::styled(
                        format!("{piece}{}", " ".repeat(pad)),
                        ctx_text_style,
                    ));
                }
                None => {
                    row_spans.push(Span::styled(" ".repeat(right_w), panel_style));
                }
            }

            lines.push(Line::from(row_spans));
        }

        if total > max_rows {
            let remaining = total - max_rows;
            let unit = if remaining == 1 { "line" } else { "lines" };
            let more = format!("  ... (+{remaining} more {unit}; click to expand)");
            let piece = truncate_to(&more, w);
            let pad = w.saturating_sub(piece.chars().count());
            lines.push(Line::from(vec![
                Span::styled(piece, ctx_num_style),
                Span::styled(" ".repeat(pad), panel_style),
            ]));
        } else if self.state.is_expanded && total > 5 {
            lines.push(Line::from(vec![Span::styled(
                "  ... (click to collapse)",
                ctx_num_style,
            )]));
        }

        // 1-row bottom padding
        lines.push(blank_panel_line());
    }

    /// Edit / patch body (unified view for narrow widths): a unified diff with
    /// a dim line-number gutter and full-width dark green / dark red
    /// backgrounds for additions and deletions. Diffs are truncated to the
    /// first 8 visible lines with a muted `... (+N more lines)` indicator.
    fn render_diff(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        let (mut old_line, mut new_line, patch_lines) = self.collect_diff_entries();
        let total = patch_lines.len();
        let max_rows = if self.state.is_expanded {
            usize::MAX
        } else {
            5
        };
        let added_bg = Style::default()
            .bg(Color::Rgb(20, 50, 20))
            .fg(Color::Rgb(0, 255, 0));
        let removed_bg = Style::default()
            .bg(Color::Rgb(50, 20, 20))
            .fg(Color::Rgb(255, 0, 0));
        let dim = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);

        for (emitted, (kind, text)) in patch_lines.iter().enumerate() {
            if emitted >= max_rows {
                break;
            }

            let (gutter, style) = match *kind {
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

        if total > max_rows {
            let remaining = total - max_rows;
            let unit = if remaining == 1 { "line" } else { "lines" };
            lines.push(Line::from(Span::styled(
                format!("... (+{remaining} more {unit}; click to expand)"),
                dim,
            )));
        } else if self.state.is_expanded && total > 5 {
            lines.push(Line::from(Span::styled("... (click to collapse)", dim)));
        }
    }

    /// Renders a colorful 4-line background-agent block (1 top padding row,
    /// `◆ delegate agent - {name}`, `{spinner|✓|✗} running agent - {name}`,
    /// 1 bottom padding row) for `subagent` / `spawn_agent` without showing
    /// the raw prompt text.
    fn render_subagent_block(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let agent = self.state.subagent_name();
        let (
            block_bg,
            border_fg,
            delegate_fg,
            icon_fg,
            accent_fg,
            hint_fg,
            status_icon,
            status_text,
        ) = if self.state.is_error {
            (
                Color::Rgb(42, 16, 22),
                Color::Rgb(248, 113, 113),
                Color::Rgb(254, 202, 202),
                Color::Rgb(248, 113, 113),
                Color::Rgb(248, 113, 113),
                Color::Rgb(252, 165, 165),
                "✗",
                format!("running agent - {agent} (failed)"),
            )
        } else if self.state.completed || self.state.output.is_some() {
            (
                Color::Rgb(28, 20, 48),
                Color::Rgb(168, 85, 247),
                Color::Rgb(233, 213, 255),
                Color::Rgb(56, 189, 248),
                Color::Rgb(52, 211, 153),
                Color::Rgb(167, 139, 250),
                "✓",
                format!("running agent - {agent} (done)"),
            )
        } else {
            let frame_idx = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| (d.as_millis() / 80) as usize % SPINNER_FRAMES.len())
                .unwrap_or(0);
            (
                Color::Rgb(28, 20, 48),
                Color::Rgb(168, 85, 247),
                Color::Rgb(233, 213, 255),
                Color::Rgb(56, 189, 248),
                Color::Rgb(250, 204, 21),
                Color::Rgb(167, 139, 250),
                SPINNER_FRAMES[frame_idx],
                format!("running agent - {agent}"),
            )
        };
        let border_style = Style::default()
            .fg(border_fg)
            .bg(block_bg)
            .add_modifier(Modifier::BOLD);
        let block_w = (width as usize).saturating_sub(2).clamp(24, 72);
        let blank_pad = " ".repeat(block_w.saturating_sub(3));
        let pad_line = || {
            Line::from(vec![
                Span::styled("┃  ", border_style),
                Span::styled(blank_pad.clone(), Style::default().bg(block_bg)),
            ])
        };

        // 1-row top padding inside the agent block
        lines.push(pad_line());

        let delegate_label = format!("delegate agent - {agent}");
        let row1_used = 5 + delegate_label.chars().count();
        let row1_pad = " ".repeat(block_w.saturating_sub(row1_used));
        lines.push(Line::from(vec![
            Span::styled("┃  ", border_style),
            Span::styled(
                "◆ ",
                Style::default()
                    .fg(icon_fg)
                    .bg(block_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                delegate_label,
                Style::default()
                    .fg(delegate_fg)
                    .bg(block_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(row1_pad, Style::default().bg(block_bg)),
        ]));

        let hint = "   [click to open]";
        let row2_used = 3
            + status_icon.chars().count()
            + 1
            + status_text.chars().count()
            + hint.chars().count();
        let row2_pad = " ".repeat(block_w.saturating_sub(row2_used));
        lines.push(Line::from(vec![
            Span::styled("┃  ", border_style),
            Span::styled(
                format!("{status_icon} {status_text}"),
                Style::default()
                    .fg(accent_fg)
                    .bg(block_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                hint,
                Style::default()
                    .fg(hint_fg)
                    .bg(block_bg)
                    .add_modifier(Modifier::DIM),
            ),
            Span::styled(row2_pad, Style::default().bg(block_bg)),
        ]));

        // 1-row bottom padding inside the agent block
        lines.push(pad_line());
    }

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
                lines.push(
                    Span::styled(line.to_string(), Style::default().fg(self.theme.text_muted))
                        .into(),
                );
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
    expanded: bool,
) where
    I: Iterator<Item = (String, Style)>,
{
    let items: Vec<(String, Style)> = lines_iter.collect();
    let total = items.len();
    let shown = if expanded { total } else { total.min(5) };
    for (line, style) in items.into_iter().take(shown) {
        lines.push(Line::from(Span::styled(line, style)));
    }
    if !expanded && total > shown {
        let remaining = total - shown;
        let unit = if remaining == 1 { "line" } else { "lines" };
        lines.push(Line::from(Span::styled(
            format!("... (+{remaining} more {unit}; click to expand)"),
            muted_style,
        )));
    } else if expanded && total > 5 {
        lines.push(Line::from(Span::styled(
            "... (click to collapse)",
            muted_style,
        )));
    }
}

/// Truncates `text` to at most `width` columns, always cutting on a character
/// boundary so multi-byte characters are never split.
fn truncate_to(text: &str, width: usize) -> String {
    text.char_indices().nth(width).map_or_else(
        || text.to_string(),
        |(byte_idx, _)| text[..byte_idx].to_string(),
    )
}

/// Computes a context-aware diff from `old_str` and `new_str`, identifying
/// common prefix and suffix lines so unchanged lines are emitted as context
/// (`' '`) rather than false `-`/`+` lines, and resolving 1-based starting line
/// numbers from the file on disk when available.
pub(crate) fn compute_contextual_diff(
    path: Option<&str>,
    old_str: &str,
    new_str: &str,
) -> (u32, u32, Vec<(char, String)>) {
    let old_lines: Vec<&str> = if old_str.is_empty() {
        Vec::new()
    } else {
        old_str.split('\n').collect()
    };
    let new_lines: Vec<&str> = if new_str.is_empty() {
        Vec::new()
    } else {
        new_str.split('\n').collect()
    };

    let mut prefix_len = 0;
    while prefix_len < old_lines.len()
        && prefix_len < new_lines.len()
        && old_lines[prefix_len] == new_lines[prefix_len]
    {
        prefix_len += 1;
    }

    let mut suffix_len = 0;
    while suffix_len < (old_lines.len().saturating_sub(prefix_len))
        && suffix_len < (new_lines.len().saturating_sub(prefix_len))
        && old_lines[old_lines.len() - 1 - suffix_len]
            == new_lines[new_lines.len() - 1 - suffix_len]
    {
        suffix_len += 1;
    }

    // Resolve the 1-based starting line number from disk if the file exists.
    let mut base_line = 1u32;
    let mut disk_context_before: Vec<String> = Vec::new();
    if let Some(file_path) = path.filter(|p| !p.is_empty()) {
        if let Ok(file_content) = std::fs::read_to_string(file_path) {
            let needle = if !new_str.is_empty() && file_content.contains(new_str) {
                Some(new_str)
            } else if !old_str.is_empty() && file_content.contains(old_str) {
                Some(old_str)
            } else {
                None
            };
            if let Some(needle) = needle {
                if let Some(pos) = file_content.find(needle) {
                    let before = &file_content[..pos];
                    let lines_before: Vec<&str> = before.split('\n').collect();
                    // The match starts on line `lines_before.len()` (1-based).
                    base_line = lines_before.len().max(1) as u32;
                    // If the snippet itself had no leading context lines and
                    // starts after line 1, include the preceding line from disk.
                    if prefix_len == 0 && lines_before.len() >= 2 {
                        let prev_line = lines_before[lines_before.len() - 2];
                        disk_context_before.push(prev_line.to_string());
                        base_line = base_line.saturating_sub(1).max(1);
                    }
                }
            }
        }
    }

    // Keep at most 1 leading context line from the common prefix (matching
    // OpenCode's compact hunk header offset).
    let skip_prefix = prefix_len.saturating_sub(1);
    let start_line = base_line.saturating_add(skip_prefix as u32);
    let keep_suffix = suffix_len.min(1);

    let mut entries = Vec::new();
    for ctx in disk_context_before {
        entries.push((' ', ctx));
    }
    for line in &old_lines[skip_prefix..prefix_len] {
        entries.push((' ', (*line).to_string()));
    }
    for line in &old_lines[prefix_len..old_lines.len().saturating_sub(suffix_len)] {
        entries.push(('-', (*line).to_string()));
    }
    for line in &new_lines[prefix_len..new_lines.len().saturating_sub(suffix_len)] {
        entries.push(('+', (*line).to_string()));
    }
    let suffix_start = old_lines.len().saturating_sub(suffix_len);
    for line in &old_lines[suffix_start..suffix_start + keep_suffix] {
        entries.push((' ', (*line).to_string()));
    }

    (start_line, start_line, entries)
}

/// Parses a unified diff hunk header (`@@ -old_start,old_len +new_start,new_len @@`)
/// and returns `(old_start, new_start)`.
fn parse_hunk_header(header: &str) -> Option<(u32, u32)> {
    let body = header.strip_prefix("@@")?.split("@@").next()?.trim();
    let mut parts = body.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let old_start = old_part.split(',').next()?.parse::<u32>().ok()?;
    let new_start = new_part.split(',').next()?.parse::<u32>().ok()?;
    Some((old_start.max(1), new_start.max(1)))
}

type SplitDiffHalf = Option<(u32, char, String)>;

/// Pairs unified `(kind, text)` diff lines into side-by-side `(left, right)` rows.
fn build_split_diff_rows(
    entries: &[(char, String)],
    old_line: &mut u32,
    new_line: &mut u32,
) -> Vec<(SplitDiffHalf, SplitDiffHalf)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        match entries[i].0 {
            ' ' => {
                let text = entries[i].1.clone();
                rows.push((
                    Some((*old_line, ' ', text.clone())),
                    Some((*new_line, ' ', text)),
                ));
                *old_line += 1;
                *new_line += 1;
                i += 1;
            }
            '-' | '+' => {
                let mut removed = Vec::new();
                let mut added = Vec::new();
                while i < entries.len() && entries[i].0 != ' ' {
                    if entries[i].0 == '-' {
                        removed.push((*old_line, '-', entries[i].1.clone()));
                        *old_line += 1;
                    } else if entries[i].0 == '+' {
                        added.push((*new_line, '+', entries[i].1.clone()));
                        *new_line += 1;
                    }
                    i += 1;
                }
                let pair_len = removed.len().max(added.len());
                let mut rem_iter = removed.into_iter();
                let mut add_iter = added.into_iter();
                for _ in 0..pair_len {
                    rows.push((rem_iter.next(), add_iter.next()));
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    rows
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
