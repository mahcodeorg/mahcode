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
use std::time::{Duration, Instant};

use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;
use crate::widgets::single_line;
use tool_card_wrap::{SplitStyles, wrap_source_line, wrap_split_entry};

const UNKNOWN_SUBAGENT_STATUS: &str = "__mahcode_subagent_status_unknown__";

#[cfg(test)]
#[path = "tool_card_tests.rs"]
mod tool_card_tests;

#[path = "tool_card_todo.rs"]
mod tool_card_todo;

#[path = "tool_card_file.rs"]
mod tool_card_file;

#[path = "tool_card_diagnostic.rs"]
mod tool_card_diagnostic;

#[path = "tool_card_wrap.rs"]
mod tool_card_wrap;

#[path = "tool_card_skill.rs"]
mod tool_card_skill;

#[path = "tool_card_compact.rs"]
mod tool_card_compact;

#[path = "tool_card_details.rs"]
mod tool_card_details;

#[path = "tool_card_subagent.rs"]
mod tool_card_subagent;

#[path = "tool_card_browser.rs"]
mod tool_card_browser;

/// State for a tool card.
#[derive(Clone, Debug)]
pub struct ToolCardState {
    /// The tool name (`bash`, `read`, `write`, `edit`, `subagent`, ...).
    pub tool_name: String,
    /// Structured tool arguments (e.g. `{"command": "..."}`).
    pub arguments: Value,
    /// Tool output, if any has been captured.
    pub output: Option<String>,
    /// Images returned alongside the tool output (e.g. browser screenshots).
    pub images: Vec<mahcode_core::ImageAttachment>,
    /// Whether the tool finished with an error.
    pub is_error: bool,
    /// Whether the tool has finished running (`true` once its
    /// `ToolCompleted` event arrived, even when no output was captured).
    pub completed: bool,
    /// The card was closed by the end of its turn while the call was still
    /// running, so it never reported a result (an orphaned call). Renders as
    /// "interrupted" rather than as a success or a failure.
    pub interrupted: bool,
    /// Whether the card body is expanded.
    pub is_expanded: bool,
    /// Child session associated with a `subagent` / `spawn_agent` call.
    pub subagent_session_id: Option<mahcode_core::SessionId>,
    /// Effective model learned from child-session metadata, when available.
    pub subagent_model_id: Option<String>,
    /// UI-only timer for the visible subagent card.
    pub subagent_started_at: Option<Instant>,
    /// Frozen elapsed time for completed subagent cards.
    pub subagent_elapsed: Option<Duration>,
}

impl Default for ToolCardState {
    fn default() -> Self {
        Self {
            tool_name: String::new(),
            arguments: Value::Null,
            output: None,
            images: Vec::new(),
            is_error: false,
            completed: false,
            interrupted: false,
            is_expanded: false,
            subagent_session_id: None,
            subagent_model_id: None,
            subagent_started_at: None,
            subagent_elapsed: None,
        }
    }
}

impl ToolCardState {
    /// A bash/shell command card.
    pub fn bash(command: impl Into<String>) -> Self {
        Self {
            tool_name: "bash".to_string(),
            arguments: serde_json::json!({ "command": command.into() }),
            ..Self::default()
        }
    }

    /// A file read card.
    pub fn read(path: impl Into<String>) -> Self {
        Self {
            tool_name: "read".to_string(),
            arguments: serde_json::json!({ "path": path.into() }),
            ..Self::default()
        }
    }

    /// A file write card.
    pub fn write(path: impl Into<String>) -> Self {
        Self {
            tool_name: "write".to_string(),
            arguments: serde_json::json!({ "path": path.into() }),
            ..Self::default()
        }
    }

    /// An edit / patch card.
    pub fn edit(path: impl Into<String>, patch: impl Into<String>) -> Self {
        Self {
            tool_name: "edit".to_string(),
            arguments: serde_json::json!({ "path": path.into(), "patch": patch.into() }),
            ..Self::default()
        }
    }

    /// A compact transcript card for a spawned child subagent.
    pub fn subagent(agent: impl Into<String>, task: impl Into<String>) -> Self {
        Self {
            tool_name: "subagent".to_string(),
            arguments: serde_json::json!({ "agent": agent.into(), "task": task.into() }),
            ..Self::default()
        }
    }

    /// Sets the tool output and returns the state for chaining.
    pub fn with_output(mut self, output: impl Into<String>) -> Self {
        self.output = Some(output.into());
        self
    }

    /// Attaches tool result images (e.g. browser screenshots) for inline preview.
    pub fn with_images(mut self, images: Vec<mahcode_core::ImageAttachment>) -> Self {
        self.images = images;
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

    /// Effective child model for display. Child-session metadata takes
    /// precedence; an explicit model argument is a truthful fallback.
    pub fn subagent_model(&self) -> Option<&str> {
        self.subagent_model_id.as_deref().or_else(|| {
            self.arguments
                .get("model")
                .or_else(|| self.arguments.get("model_id"))
                .and_then(Value::as_str)
                .filter(|model| !model.trim().is_empty())
        })
    }

    /// Elapsed duration while running, or the frozen duration after finish.
    pub fn subagent_duration(&self) -> Option<Duration> {
        self.subagent_elapsed
            .or_else(|| self.subagent_started_at.map(|started| started.elapsed()))
    }

    /// Freeze the display timer at the current elapsed duration.
    pub(crate) fn finish_subagent_timer(&mut self) {
        if self.subagent_elapsed.is_none() {
            self.subagent_elapsed = self.subagent_started_at.map(|started| started.elapsed());
        }
    }

    /// Whether this subagent call returns immediately while its child runs.
    pub fn is_background_subagent(&self) -> bool {
        matches!(self.tool_name.as_str(), "subagent" | "spawn_agent")
            && self.arguments.get("mode").and_then(Value::as_str) == Some("background")
    }

    /// Marks a restored background card whose child status is not known yet.
    /// This renders neutrally without implying that it is still running or
    /// that it completed successfully.
    pub fn with_unknown_subagent_status(mut self) -> Self {
        self.output = Some(UNKNOWN_SUBAGENT_STATUS.to_string());
        self
    }

    /// Whether this card is waiting for an authoritative lifecycle outcome.
    pub fn subagent_status_unknown(&self) -> bool {
        self.is_background_subagent() && self.output.as_deref() == Some(UNKNOWN_SUBAGENT_STATUS)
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
        if matches!(self.state.tool_name.as_str(), "subagent" | "spawn_agent") {
            return tool_card_subagent::render(self.state, self.theme, width);
        }
        if matches!(self.state.tool_name.as_str(), "edit" | "patch") {
            let has_diff = self.state.arguments.get("old_string").is_some()
                || self.state.arguments.get("new_string").is_some()
                || self
                    .state
                    .arguments
                    .get("patch")
                    .and_then(Value::as_str)
                    .is_some_and(|patch| !patch.is_empty());
            if self.state.is_error && !has_diff {
                let mut lines = vec![self.title_line(width)];
                self.render_call_arguments(&mut lines, width);
                self.render_call_output(&mut lines, width);
                return lines;
            }
            let mut lines = Vec::new();
            self.render_edit_block(&mut lines, width);
            if self.state.is_error {
                self.render_call_arguments(&mut lines, width);
                self.render_call_output(&mut lines, width);
            }
            return lines;
        }
        if self.state.tool_name == "write" {
            let mut lines = if self.state.is_error {
                vec![self.title_line(width)]
            } else {
                Vec::new()
            };
            self.render_file(&mut lines, width);
            return lines;
        }
        let mut lines = vec![self.title_line(width)];
        // Keep the transcript quiet by default: every tool occupies one compact
        // summary row unless it carries images (e.g. screenshots) to preview inline.
        if !self.state.is_expanded {
            if !self.state.images.is_empty() {
                tool_card_browser::render_collapsed_previews(
                    self.state,
                    self.theme,
                    width,
                    &mut lines,
                );
            }
            return lines;
        }
        match self.state.tool_name.as_str() {
            "bash" | "shell" => self.render_bash(&mut lines, width),
            "read" | "write" => self.render_file(&mut lines, width),
            "todo" => self.render_todo(&mut lines),
            "skill" => self.render_skill(&mut lines, width),
            "agents" | "glob" | "question" | "session_migration" => {
                self.render_compact_details(&mut lines, width)
            }
            name if name.starts_with("browser_") => {
                tool_card_browser::render_expanded(self, &mut lines, width);
            }
            _ => self.render_generic(&mut lines, width),
        }
        lines
    }

    /// The shared compact row: a muted green success dot, red failure dot,
    /// dimmed interrupted dot, or accent running dot, followed by the tool name
    /// and a dimmed single-line argument summary truncated to `width`.
    fn title_line(&self, width: u16) -> Line<'static> {
        let name = self.state.tool_name.as_str();
        let (icon, icon_style) = if self.state.is_error {
            ("●", self.theme.danger)
        } else if self.state.interrupted {
            ("●", self.theme.text_muted)
        } else if self.state.completed
            || self.state.output.is_some()
            || !self.state.images.is_empty()
        {
            ("●", self.theme.success_muted)
        } else {
            ("●", self.theme.accent)
        };
        let (head, detail): (String, String) = match name {
            "bash" | "shell" => (
                name.to_string(),
                self.state.command().map(single_line).unwrap_or_default(),
            ),
            "read" | "write" | "edit" | "patch" => (
                name.to_string(),
                self.state
                    .path()
                    .map(single_line)
                    .unwrap_or_default(),
            ),
            "todo" => (self.todo_summary(), String::new()),
            "skill" | "agents" | "glob" | "grep" | "question" | "session_migration" => {
                (tool_card_compact::title(self.state), String::new())
            }
            "subagent" | "spawn_agent" => {
                let agent = self
                    .state
                    .arguments
                    .get("name")
                    .or_else(|| self.state.arguments.get("agent"))
                    .or_else(|| self.state.arguments.get("path"))
                    .and_then(Value::as_str)
                    .unwrap_or("agent");
                (name.to_string(), single_line(agent))
            }
            name if name.starts_with("browser_") => tool_card_browser::title_parts(self.state),
            _ => (
                name.to_string(),
                tool_card_compact::summarize_generic_args(name, &self.state.arguments),
            ),
        };
        let available = usize::from(width).saturating_sub(2);
        let (head, detail) = tool_card_compact::fit_title_parts(&head, &detail, available);
        let head_style = Style::default().fg(self.theme.text_muted);
        let detail_style = Style::default()
            .fg(self.theme.text_muted)
            .add_modifier(Modifier::DIM);
        let mut spans = vec![
            Span::styled(
                icon,
                Style::default().fg(icon_style).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", Style::default()),
            Span::styled(head, head_style),
        ];
        if !detail.is_empty() {
            spans.push(Span::styled(format!(" {detail}"), detail_style));
        }
        Line::from(spans)
    }

    /// Expanded shell details include the entire command even when its
    /// collapsed summary had to be clipped to fit the transcript width.
    fn render_bash(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if let Some(command) = self.state.command() {
            let label_style = Style::default()
                .fg(self.theme.text_muted)
                .add_modifier(Modifier::DIM | Modifier::BOLD);
            let command_style = Style::default().fg(self.theme.text_primary);
            lines.push(Span::styled("command", label_style).into());
            let wrap_width = usize::from(width).max(1);
            for raw_line in command.split('\n') {
                let chars: Vec<char> = raw_line.chars().collect();
                if chars.is_empty() {
                    lines.push(Line::from(""));
                } else {
                    for chunk in chars.chunks(wrap_width) {
                        lines.push(Line::from(Span::styled(
                            chunk.iter().collect::<String>(),
                            command_style,
                        )));
                    }
                }
            }
        }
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

        let patch_source = self
            .state
            .arguments
            .get("patch")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .unwrap_or_default();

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

    /// Renders a `BlockTool` (`← Edit <path>`) with a `#141414`
    /// surface background, 1-row top/bottom padding, 1-row header gap, and a
    /// side-by-side split diff view.
    fn render_edit_block(&self, lines: &mut Vec<Line<'static>>, width: u16) {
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
        let header_pad = w.saturating_sub(usize::from(header_piece.cell_width()));
        lines.push(Line::from(vec![
            Span::styled(header_piece, Style::default().fg(header_fg).bg(panel_bg)),
            Span::styled(" ".repeat(header_pad), panel_style),
        ]));

        // 1-row gap below header before diff rows
        lines.push(blank_panel_line());

        if w < 84 {
            self.render_diff(lines, width);
            lines.push(blank_panel_line());
            return;
        }

        let (mut old_line, mut new_line, entries) = self.collect_diff_entries();
        let split_rows = build_split_diff_rows(&entries, &mut old_line, &mut new_line);
        let max_rows = usize::MAX;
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
        let split_styles = SplitStyles {
            panel: panel_style,
            context_number: ctx_num_style,
            context_text: ctx_text_style,
            removed_number: rem_num_style,
            removed_text: rem_text_style,
            added_number: add_num_style,
            added_text: add_text_style,
        };

        for (left, right) in split_rows.into_iter().take(max_rows) {
            let left_rows = wrap_split_entry(left.as_ref(), left_w, false, split_styles);
            let right_rows = wrap_split_entry(right.as_ref(), right_w, true, split_styles);
            for row in 0..left_rows.len().max(right_rows.len()) {
                let mut spans = Vec::with_capacity(4);
                spans.extend(
                    left_rows
                        .get(row)
                        .cloned()
                        .unwrap_or_else(|| vec![Span::styled(" ".repeat(left_w), panel_style)]),
                );
                spans.extend(
                    right_rows
                        .get(row)
                        .cloned()
                        .unwrap_or_else(|| vec![Span::styled(" ".repeat(right_w), panel_style)]),
                );
                lines.push(Line::from(spans));
            }
        }

        if total > max_rows {
            let remaining = total - max_rows;
            let unit = if remaining == 1 { "line" } else { "lines" };
            let more = format!("  ... (+{remaining} more {unit}; click to expand)");
            let piece = truncate_to(&more, w);
            let pad = w.saturating_sub(usize::from(piece.cell_width()));
            lines.push(Line::from(vec![
                Span::styled(piece, ctx_num_style),
                Span::styled(" ".repeat(pad), panel_style),
            ]));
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
        let max_rows = usize::MAX;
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

            let (mut gutter, style) = match *kind {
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

            if width == 0 {
                continue;
            }
            if usize::from(gutter.cell_width()) >= usize::from(width) {
                gutter = truncate_to(&gutter, usize::from(width).saturating_sub(1));
            }
            let gutter_width = usize::from(gutter.cell_width());
            let available = usize::from(width).saturating_sub(gutter_width);
            let chunks = wrap_source_line(text, available);
            for (index, chunk) in chunks.into_iter().enumerate() {
                let line_gutter = if index == 0 {
                    gutter.clone()
                } else {
                    " ".repeat(gutter_width)
                };
                let padding = available.saturating_sub(usize::from(chunk.cell_width()));
                lines.push(Line::from(vec![
                    Span::styled(line_gutter, dim),
                    Span::styled(format!("{chunk}{}", " ".repeat(padding)), style),
                ]));
            }
        }

        if total > max_rows {
            let remaining = total - max_rows;
            let unit = if remaining == 1 { "line" } else { "lines" };
            lines.push(Line::from(Span::styled(
                format!("... (+{remaining} more {unit}; click to expand)"),
                dim,
            )));
        }
    }

    /// Fallback body for unknown tools: optional image previews plus pretty-printed arguments.
    ///
    /// `null` arguments (or anything that fails to serialize) render nothing
    /// instead of a raw `"null"` line.
    fn render_generic(&self, lines: &mut Vec<Line<'static>>, width: u16) {
        if !self.state.images.is_empty() {
            tool_card_browser::render_expanded_previews(self.state, self.theme, width, lines);
        }
        if !self.state.arguments.is_null()
            && let Ok(pretty) = serde_json::to_string_pretty(&self.state.arguments)
        {
            for line in pretty.split('\n') {
                lines.push(
                    Span::styled(line.to_string(), Style::default().fg(self.theme.text_muted))
                        .into(),
                );
            }
        }
        if let Some(output) = &self.state.output {
            lines.push(Line::from(Span::styled(
                "output",
                Style::default()
                    .fg(self.theme.text_muted)
                    .add_modifier(Modifier::BOLD),
            )));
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

/// Truncates text at grapheme boundaries to at most `width` display cells.
fn truncate_to(text: &str, width: usize) -> String {
    if usize::from(text.cell_width()) <= width {
        return text.to_string();
    }
    let mut output = String::new();
    let mut used = 0;
    for grapheme in Line::from(text.to_string()).styled_graphemes(Style::default()) {
        let cell_width = usize::from(grapheme.symbol.cell_width());
        if used + cell_width > width {
            break;
        }
        output.push_str(grapheme.symbol);
        used += cell_width;
    }
    output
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

    // Keep at most 1 leading context line from the common prefix (compact
    // hunk header offset).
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
