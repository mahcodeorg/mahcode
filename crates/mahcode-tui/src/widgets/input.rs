//! Interactive command & message input bar.
//!
//! [`InputWidget`] renders a dark-surface input card: a single left accent
//! border (theme accent, bold) over a `box_bg` surface, an editable text
//! buffer starting at the left padding, and a steady vivid-cyan block caret
//! (`█`). Under the buffer it renders the `<agent> · <model> · <reasoning>`
//! subline on the bottom row inside the card. [`InputState`] owns the
//! buffer, cursor position, command history, and the subline labels.
//!
//! Design notes (mirrors JCode's input card):
//! - No `>` prompt: the buffer starts cleanly at the left padding.
//! - Left border only (`Borders::LEFT`), never a full 4-sided rectangle.
//! - Card background is a dark surface (`rgb(18, 18, 20)`).
//! - Left padding: 2 columns. Top padding: 1 row when height >= 4; bottom
//!   padding: 1 row when height >= 5.
//! - No placeholder text ("Type a message...") is ever rendered.
//! - The caret is a steady cyan block, not a blinking cursor.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Widget};

use crate::theme::TuiTheme;

/// Dark surface background for the input card body (`rgb(18, 18, 20)`), per
/// the JCode reference (`Color::Rgb(24, 24, 27)` or `Color::Rgb(18, 18, 20)`).
const BOX_BG: Color = Color::Rgb(18, 18, 20);

/// Left inner padding in columns, inside the left border.
const LEFT_PAD: u16 = 2;

/// Agent name in the subline: magenta bold (`rgb(217, 70, 239)`).
const AGENT_NAME_COLOR: Color = Color::Rgb(217, 70, 239);

/// Format the selected model metadata for the composer subline.
///
/// Model IDs and provider metadata use canonical lowercase identifiers, while
/// the composer shows the provider's familiar display name next to the model.
pub fn format_model_label(provider: &str, model: &str) -> String {
    let provider = match provider.to_ascii_lowercase().as_str() {
        "wirellm" => "WireLLM",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" => "Google",
        "gemini" => "Gemini",
        _ => provider,
    };

    if provider.is_empty() {
        model.to_string()
    } else {
        format!("{provider} / {model}")
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod input_tests;

/// State for the input bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputState {
    /// The text buffer.
    pub buffer: String,
    /// Cursor position as a byte index into `buffer`, always on a char
    /// boundary.
    pub cursor: usize,
    /// Command history, oldest first.
    pub history: Vec<String>,
    /// Index into `history` while navigating (`None` = editing live buffer).
    pub history_index: Option<usize>,
    /// Agent name shown in the input subline (e.g. `"Code"`).
    pub agent_label: String,
    /// Configured model's display name shown in the input subline.
    pub model_label: String,
    /// Reasoning-effort indicator shown in the input subline (e.g. `"high"`).
    pub reasoning_label: String,
    /// Animation tick for blinking caret.
    pub tick: u64,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            buffer: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_index: None,
            agent_label: "Code".to_string(),
            model_label: String::new(),
            reasoning_label: "high".to_string(),
            tick: 0,
        }
    }
}

impl InputState {
    /// Creates an empty input state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts `c` at the cursor and advances the cursor past it.
    pub fn insert_char(&mut self, c: char) {
        self.buffer.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// Inserts `s` at the cursor and advances the cursor past it.
    pub fn insert_str(&mut self, s: &str) {
        self.buffer.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    /// Moves the cursor one char left, if possible.
    pub fn cursor_left(&mut self) {
        let mut pos = self.cursor.saturating_sub(1);
        while pos > 0 && !self.buffer.is_char_boundary(pos) {
            pos -= 1;
        }
        self.cursor = pos;
    }

    /// Moves the cursor one char right, if possible.
    pub fn cursor_right(&mut self) {
        let mut pos = self.cursor + 1;
        while pos < self.buffer.len() && !self.buffer.is_char_boundary(pos) {
            pos += 1;
        }
        if pos <= self.buffer.len() {
            self.cursor = pos;
        }
    }

    /// Moves the cursor to the beginning of the line (Cmd+Left / Home / Ctrl+A).
    pub fn cursor_home(&mut self) {
        self.cursor = 0;
    }

    /// Moves the cursor to the end of the line (Cmd+Right / End / Ctrl+E).
    pub fn cursor_end(&mut self) {
        self.cursor = self.buffer.len();
    }

    /// Moves the cursor one word to the left (Option+Left / Alt+Left).
    pub fn cursor_word_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prefix = &self.buffer[..self.cursor];
        // 1. Skip trailing whitespace backwards
        let non_ws = prefix.rfind(|c: char| !c.is_whitespace());
        let end_of_word = match non_ws {
            Some(idx) => idx,
            None => {
                self.cursor = 0;
                return;
            }
        };
        // 2. Find start of the word (previous whitespace or beginning)
        let before_word = &prefix[..=end_of_word];
        let word_start = before_word.rfind(|c: char| c.is_whitespace() || c.is_ascii_punctuation());
        self.cursor = match word_start {
            Some(idx) => {
                let mut pos = idx + 1;
                while pos < self.buffer.len() && !self.buffer.is_char_boundary(pos) {
                    pos += 1;
                }
                pos
            }
            None => 0,
        };
    }

    /// Moves the cursor one word to the right (Option+Right / Alt+Right).
    pub fn cursor_word_right(&mut self) {
        if self.cursor >= self.buffer.len() {
            return;
        }
        let suffix = &self.buffer[self.cursor..];
        let non_word = suffix.find(|c: char| !c.is_whitespace());
        let start = match non_word {
            Some(idx) => self.cursor + idx,
            None => self.buffer.len(),
        };
        if start >= self.buffer.len() {
            self.cursor = self.buffer.len();
            return;
        }
        let rest = &self.buffer[start..];
        let word_end = rest.find(|c: char| c.is_whitespace() || c.is_ascii_punctuation());
        self.cursor = match word_end {
            Some(idx) => start + idx,
            None => self.buffer.len(),
        };
        while self.cursor < self.buffer.len() && !self.buffer.is_char_boundary(self.cursor) {
            self.cursor += 1;
        }
    }

    /// Deletes from the cursor back to the start of the current or previous word
    /// (Option+Backspace / Alt+Backspace / Ctrl+W).
    pub fn delete_word_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let old_cursor = self.cursor;
        self.cursor_word_left();
        let new_cursor = self.cursor;
        self.buffer.drain(new_cursor..old_cursor);
    }

    /// Deletes from the cursor back to the beginning of the line (Cmd+Backspace / Ctrl+U).
    pub fn delete_to_beginning(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.buffer.drain(0..self.cursor);
        self.cursor = 0;
    }

    /// Removes the char before the cursor and returns it.
    pub fn backspace(&mut self) -> Option<char> {
        if self.cursor == 0 {
            return None;
        }
        let mut start = self.cursor - 1;
        while start > 0 && !self.buffer.is_char_boundary(start) {
            start -= 1;
        }
        let c = self.buffer[..self.cursor].chars().next_back()?;
        self.buffer.drain(start..self.cursor);
        self.cursor = start;
        Some(c)
    }

    /// Removes the char under the cursor and returns it.
    pub fn delete(&mut self) -> Option<char> {
        if self.cursor >= self.buffer.len() {
            return None;
        }
        let mut end = self.cursor + 1;
        while end < self.buffer.len() && !self.buffer.is_char_boundary(end) {
            end += 1;
        }
        let c = self.buffer[self.cursor..].chars().next()?;
        self.buffer.drain(self.cursor..end);
        Some(c)
    }

    /// Submits the current line: clears the buffer, appends it to history,
    /// and returns it. Returns `None` for empty / whitespace-only lines.
    pub fn submit(&mut self) -> Option<String> {
        if self.buffer.trim().is_empty() {
            return None;
        }
        let line = std::mem::take(&mut self.buffer);
        self.cursor = 0;
        self.history_index = None;
        self.history.push(line.clone());
        Some(line)
    }

    /// Navigates one step up in history, replacing the buffer with the
    /// history entry.
    pub fn history_up(&mut self) -> Option<&str> {
        if self.history.is_empty() {
            return None;
        }
        let idx = match self.history_index {
            None => self.history.len() - 1,
            Some(i) if i > 0 => i - 1,
            Some(i) => i,
        };
        self.history_index = Some(idx);
        self.buffer = self.history[idx].clone();
        self.cursor = self.buffer.len();
        Some(&self.history[idx])
    }

    /// Navigates one step down in history. Returns `None` at the bottom of
    /// history, where the buffer is cleared.
    pub fn history_down(&mut self) -> Option<&str> {
        match self.history_index {
            None => None,
            Some(i) if i + 1 < self.history.len() => {
                let idx = i + 1;
                self.history_index = Some(idx);
                self.buffer = self.history[idx].clone();
                self.cursor = self.buffer.len();
                Some(&self.history[idx])
            }
            Some(_) => {
                self.history_index = None;
                self.buffer.clear();
                self.cursor = 0;
                None
            }
        }
    }

    /// Returns the slash command word if the buffer starts with one
    /// (e.g. `"/help"` → `Some("help")`), `None` otherwise.
    pub fn slash_command(&self) -> Option<&str> {
        let trimmed = self.buffer.trim_start();
        if !trimmed.starts_with('/') {
            return None;
        }
        let rest = &trimmed[1..];
        let word = rest.split_whitespace().next()?;
        if word.is_empty() { None } else { Some(word) }
    }

    /// Returns `true` if the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// Clears the buffer and cancels history navigation.
    pub fn clear(&mut self) {
        self.buffer.clear();
        self.cursor = 0;
        self.history_index = None;
    }
}

/// Text shown in the input card while inspecting a child subagent session:
/// the input bar is view-only there — nothing can be typed or sent.
const VIEW_ONLY_PLACEHOLDER: &str = "[Subagent session: view-only]";

/// The input bar widget.
pub struct InputWidget<'a> {
    /// The input state.
    pub state: &'a InputState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Whether the input bar is view-only (set while inspecting a child
    /// subagent session): renders `[Subagent session: view-only]` instead of
    /// the buffer, draws no caret, and uses a muted border.
    pub view_only: bool,
}

impl<'a> InputWidget<'a> {
    /// Builds the two lines rendered by the widget: line 0 is the buffer
    /// starting at the left padding (nothing is rendered when the buffer is
    /// empty — there is no prompt and no placeholder text), line 1 is the
    /// `<agent> · <model> · <reasoning>` subline. `width` is reserved for
    /// future wrapping and is currently unused. When `view_only` is set and
    /// the buffer is empty, line 0 is `[Subagent session: view-only]`.
    pub fn render_lines(&self, _width: u16) -> Vec<Line<'_>> {
        let buffer_span = if self.view_only {
            Span::styled(
                VIEW_ONLY_PLACEHOLDER,
                Style::default().fg(self.theme.text_muted).bg(BOX_BG),
            )
        } else if self.state.buffer.is_empty() {
            // No prompt and no placeholder text: render nothing on an empty
            // buffer.
            Span::styled("", Style::default().bg(BOX_BG))
        } else {
            Span::styled(
                &self.state.buffer,
                Style::default().fg(self.theme.text_primary).bg(BOX_BG),
            )
        };

        let separator = Style::default().fg(self.theme.text_muted).bg(BOX_BG);
        let mut subline = vec![Span::styled(
            &self.state.agent_label,
            Style::default()
                .fg(AGENT_NAME_COLOR)
                .add_modifier(Modifier::BOLD)
                .bg(BOX_BG),
        )];
        if !self.state.model_label.is_empty() {
            subline.push(Span::styled(" · ", separator));
            subline.push(Span::styled(
                &self.state.model_label,
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD)
                    .bg(BOX_BG),
            ));
        }
        subline.push(Span::styled(" · ", separator));
        subline.push(Span::styled(
            &self.state.reasoning_label,
            Style::default().fg(self.theme.warning).bg(BOX_BG),
        ));
        let subline = Line::from(subline);

        vec![Line::from(vec![buffer_span]), subline]
    }
}

impl<'a> Widget for InputWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.height < 3 || (area.width as usize) < 1 + usize::from(LEFT_PAD) + 1 {
            return;
        }

        // 1. The card: a dark surface fill plus a single left border — accent
        //    when editable, muted when view-only. No top, right, or bottom
        //    border — the card is open on three sides.
        let block = Block::default()
            .borders(Borders::LEFT)
            .border_style(
                Style::default()
                    .fg(if self.view_only {
                        self.theme.border
                    } else {
                        self.theme.accent
                    })
                    .add_modifier(Modifier::BOLD),
            )
            .style(Style::default().bg(BOX_BG));
        block.render(area, buf);

        let content_x = area.x + 1 + LEFT_PAD;
        let content_width = area.width.saturating_sub(1 + LEFT_PAD);
        if content_width == 0 {
            return;
        }
        let max_x = area.x.saturating_add(area.width);

        // 2. Inner geometry: top padding, buffer line, subline, bottom padding.
        let top_pad: u16 = if area.height >= 4 { 1 } else { 0 };
        let bottom_pad: u16 = if area.height >= 5 { 1 } else { 0 };
        let model_height: u16 = 1;

        let text_height = area
            .height
            .saturating_sub(top_pad)
            .saturating_sub(model_height)
            .saturating_sub(bottom_pad)
            .max(1);
        let text_area = Rect::new(content_x, area.y + top_pad, content_width, text_height);

        // 3. Line 0: the editable buffer (or `[Subagent session: view-only]`
        //    while inspecting a child subagent).
        let input_y = text_area.y;
        let lines = self.render_lines(text_area.width);
        write_line(buf, content_x, input_y, max_x, &lines[0]);

        // 4. Blinking vivid-cyan block caret at the cursor position.
        //    Blinks at ~2 Hz (visible for 16 ticks, hidden for 14 ticks out of 30 FPS).
        //    No caret is drawn while view-only.
        let caret_visible = !self.view_only && (self.state.tick % 30 < 18);
        if caret_visible {
            let end = self.state.cursor.min(self.state.buffer.len());
            let cursor_cols = Span::raw(&self.state.buffer[..end]).width() as u16;
            let cursor_x = content_x.saturating_add(cursor_cols);
            if cursor_x < max_x {
                let cell = &mut buf[(cursor_x, input_y)];
                cell.set_symbol("█");
                cell.set_style(
                    Style::default()
                        .fg(self.theme.accent) // vivid cyan block
                        .bg(BOX_BG),
                );
            }
        }

        // 5. Bottom row inside the card: the
        //    `<agent> · <model> · <reasoning>` subline.
        let subline_y = area.y + area.height.saturating_sub(model_height + bottom_pad);
        if lines.len() > 1 && subline_y > input_y {
            write_line(buf, content_x, subline_y, max_x, &lines[1]);
        }
    }
}

/// Writes `line` into `buf` starting at column `x` on row `y`, never writing
/// past `max_x`. The card's surface background (`BOX_BG`) is preserved:
/// span styles only overlay their foreground/modifier onto the existing cell.
fn write_line(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, line: &Line<'_>) {
    for span in line.spans.iter() {
        for ch in span.content.chars() {
            let s = ch.to_string();
            let ch_w = (Span::raw(s.as_str()).width() as u16).max(1);
            if x.saturating_add(ch_w) > max_x {
                return;
            }
            let cell = &mut buf[(x, y)];
            cell.set_symbol(&s);
            cell.set_style(cell.style().patch(span.style));
            for extra in 1..ch_w {
                let trailing = &mut buf[(x + extra, y)];
                trailing.set_symbol(" ");
                trailing.set_style(trailing.style().patch(span.style));
            }
            x = x.saturating_add(ch_w);
        }
    }
}
