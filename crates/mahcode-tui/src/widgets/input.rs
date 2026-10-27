//! Interactive command & message input bar.
//!
//! [`InputWidget`] renders a bordered input container with a magenta left
//! accent bar, a prompt (`> `), an editable text buffer, and a blinking
//! block cursor (`█`). Under the buffer it renders the
//! `<agent> · <model> · <reasoning>` subline. [`InputState`] owns the
//! buffer, cursor position, command history, the tick counter that drives
//! the cursor blink, and the subline labels.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Widget};

use crate::theme::TuiTheme;

/// Magenta used for the input box's left accent bar, its border, and the
/// agent name in the subline (`rgb(217, 70, 239)` per the OpenCode visual
/// spec).
const INPUT_ACCENT: Color = Color::Rgb(217, 70, 239);

/// One full cursor blink cycle in ticks. The cursor is visible for the first
/// half of the cycle and hidden for the second half. At the default 250ms
/// tick rate, a cycle of 16 ticks blinks once every four seconds.
const CURSOR_BLINK_CYCLE: u64 = 16;

/// Columns reserved inside the input block for the left accent bar. The
/// block border itself is drawn by [`Block`] outside the inner area.
const INNER_OFFSET_X: u16 = 1;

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
    /// Tick counter advanced once per UI tick. Drives the blinking block
    /// cursor: visible while `tick % CURSOR_BLINK_CYCLE < CURSOR_BLINK_CYCLE / 2`.
    pub tick: u64,
    /// Agent name shown in the input subline (e.g. `"Mahcode-Coder"`).
    pub agent_label: String,
    /// Model shown in the input subline (e.g. `"WireLLM: Main"`).
    pub model_label: String,
    /// Reasoning-effort indicator shown in the input subline (e.g. `"high"`).
    pub reasoning_label: String,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            buffer: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_index: None,
            tick: 0,
            agent_label: "Mahcode-Coder".to_string(),
            model_label: "WireLLM: Main".to_string(),
            reasoning_label: "high".to_string(),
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

    /// Advances the tick counter by one. Call once per
    /// [`crate::TuiEvent::Tick`] so the block cursor blinks.
    pub fn tick(&mut self) {
        self.tick = self.tick.saturating_add(1);
    }

    /// Returns `true` when the block cursor should be drawn on this frame.
    pub fn cursor_visible(&self) -> bool {
        self.tick % CURSOR_BLINK_CYCLE < CURSOR_BLINK_CYCLE / 2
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
    /// Renders the widget into two lines at `width` inner columns: line 0 is
    /// the prompt plus the buffer, line 1 is the
    /// `<agent> · <model> · <reasoning>` subline. `width` is reserved for
    /// future wrapping and is currently unused.
    pub fn render_lines(&self, _width: u16) -> Vec<Line<'_>> {
        let prompt = Span::styled(
            "> ",
            Style::default()
                .fg(self.theme.border_active)
                .add_modifier(Modifier::BOLD),
        );

        let buffer_span = if self.state.buffer.is_empty() {
            Span::styled(
                self.placeholder,
                Style::default().fg(self.theme.text_muted),
            )
        } else {
            Span::styled(
                &self.state.buffer,
                Style::default()
                    .fg(self.theme.text_primary)
                    .bg(self.theme.bg),
            )
        };

        let subline = Line::from(vec![
            Span::styled(
                &self.state.agent_label,
                Style::default()
                    .fg(INPUT_ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · ", Style::default().fg(self.theme.text_muted)),
            Span::styled(
                &self.state.model_label,
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · ", Style::default().fg(self.theme.text_muted)),
            Span::styled(
                &self.state.reasoning_label,
                Style::default().fg(self.theme.warning),
            ),
        ]);

        vec![
            Line::from(vec![prompt, buffer_span]),
            subline,
        ]
    }
}

impl<'a> Widget for InputWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(INPUT_ACCENT));
        let inner = block.inner(area);
        block.render(area, buf);

        // Left accent bar: a vertical magenta bar inside the left border,
        // spanning the full height of the input container.
        if inner.height > 0 && inner.width > INNER_OFFSET_X {
            let accent = Style::default().fg(INPUT_ACCENT);
            let accent_x = inner.x;
            let accent_bottom = inner.y.saturating_add(inner.height);
            for y in inner.y..accent_bottom {
                let cell = &mut buf[(accent_x, y)];
                cell.set_symbol("│");
                cell.set_style(accent);
            }
        }

        if inner.height == 0 || inner.width <= INNER_OFFSET_X {
            return;
        }

        let text_x = inner.x + INNER_OFFSET_X;
        let max_x = area.x.saturating_add(area.width);
        let lines = self.render_lines(inner.width.saturating_sub(INNER_OFFSET_X));

        // Line 0: prompt and buffer. The prompt occupies two columns.
        let input_y = inner.y;
        write_line(buf, text_x, input_y, max_x, &lines[0]);

        // Blinking block cursor at the current cursor position.
        if self.state.cursor_visible() {
            let cursor_x = text_x
                .saturating_add(2) // prompt width
                .saturating_add(self.state.cursor as u16);
            if cursor_x < max_x {
                let cell = &mut buf[(cursor_x, input_y)];
                cell.set_symbol("█");
                // Inverted block: background is the text foreground so the
                // cursor stands out as a solid block over the cell under it.
                cell.set_style(
                    Style::default()
                        .bg(self.theme.text_primary)
                        .fg(self.theme.bg),
                );
            }
        }

        // Line 1: the `<agent> · <model> · <reasoning>` subline.
        if inner.height > 1 && lines.len() > 1 {
            write_line(buf, text_x, input_y.saturating_add(1), max_x, &lines[1]);
        }
    }
}

/// Writes `line` into `buf` starting at column `x` on row `y`, never writing
/// past `max_x`. Returns nothing; cells past the edge are dropped.
fn write_line(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, line: &Line<'_>) {
    for span in line.spans.iter() {
        for ch in span.content.chars() {
            if x >= max_x {
                return;
            }
            let cell = &mut buf[(x, y)];
            let symbol = ch.to_string();
            cell.set_symbol(&symbol);
            cell.set_style(span.style);
            x = x.saturating_add(1);
        }
    }
}
