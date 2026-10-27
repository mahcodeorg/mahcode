//! Interactive command & message input bar.
//!
//! [`InputWidget`] renders a prompt (`> `), an editable text buffer with a
//! cursor, and a placeholder when empty. [`InputState]` owns the buffer,
//! cursor position, and command history.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::theme::TuiTheme;

#[cfg(test)]
#[path = "input_tests.rs"]
mod input_tests;

/// State for the input bar.
#[derive(Clone, Debug, Default)]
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

    /// Removes the char before the cursor and returns it.
    pub fn backspace(&mut self) -> Option<char> {
        if self.cursor == 0 {
            return None;
        }
        let mut start = self.cursor - 1;
        while start > 0 && !self.buffer.is_char_boundary(start) {
            start -= 1;
        }
        let c = self.buffer[start..self.cursor].chars().next().unwrap();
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
        let c = self.buffer[self.cursor..end].chars().next().unwrap();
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
        if word.is_empty() {
            None
        } else {
            Some(word)
        }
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

/// The input bar widget.
pub struct InputWidget<'a> {
    /// The input state.
    pub state: &'a InputState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Placeholder shown when the buffer is empty.
    pub placeholder: &'a str,
}

impl<'a> InputWidget<'a> {
    /// Renders the widget into lines at `width` inner columns, without an
    /// outer block. Used by [`Widget::render`].
    pub fn render_lines(&self, _width: u16) -> Vec<Line<'_>> {
        let mut spans: Vec<Span<'_>> = Vec::new();
        spans.push(Span::styled(
            "> ",
            Style::default()
                .fg(self.theme.border_active)
                .add_modifier(Modifier::BOLD),
        ));

        if self.state.buffer.is_empty() {
            spans.push(Span::styled(
                self.placeholder,
                Style::default().fg(self.theme.text_muted),
            ));
        } else {
            let base_style = Style::default()
                .fg(self.theme.text_primary)
                .bg(self.theme.bg);
            let mut pending = String::new();
            let mut pending_style = base_style;

            let emit = |spans: &mut Vec<Span<'_>>, text: String, style: Style| {
                if !text.is_empty() {
                    spans.push(Span::styled(text, style));
                }
            };

            for (byte_idx, ch) in self.state.buffer.char_indices() {
                let style = if byte_idx == self.state.cursor {
                    base_style.add_modifier(Modifier::REVERSED)
                } else {
                    base_style
                };
                if style != pending_style && !pending.is_empty() {
                    emit(&mut spans, std::mem::take(&mut pending), pending_style);
                }
                pending_style = style;
                pending.push(ch);
            }
            emit(&mut spans, pending, pending_style);
        }

        vec![Line::from(spans)]
    }
}

impl<'a> Widget for InputWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(self.theme.border_active);
        let lines = self.render_lines(area.width.saturating_sub(2));
        Paragraph::new(Text::from(lines))
            .block(block)
            .render(area, buf);
    }
}
