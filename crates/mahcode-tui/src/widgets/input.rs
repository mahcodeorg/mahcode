//! Interactive command & message input bar.
//!
//! [`InputWidget`] renders a dark-surface input card: a single left accent
//! border (theme accent, bold) over a `box_bg` surface, an editable text
//! buffer starting at the left padding, and a blinking vivid-cyan block caret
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
//! - The caret is a cyan block that blinks on the app animation tick.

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
/// Keep a visible breathing gap between composer text and the right edge.
const RIGHT_PAD: u16 = 1;

/// Agent name in the subline: magenta bold (`rgb(217, 70, 239)`).
const AGENT_NAME_COLOR: Color = Color::Rgb(217, 70, 239);
const PASTED_TOKEN_FG: Color = Color::Rgb(255, 181, 82);
const PASTED_TOKEN_BG: Color = Color::Rgb(74, 45, 14);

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
    /// Unsent draft saved when entering history navigation via `history_up`.
    pub history_draft: Option<String>,
    /// Agent name shown in the input subline (e.g. `"Code"`).
    pub agent_label: String,
    /// Configured model's display name shown in the input subline.
    pub model_label: String,
    /// Reasoning-effort indicator shown in the input subline (e.g. `"high"`).
    pub reasoning_label: String,
    /// Animation tick for blinking caret.
    pub tick: u64,
    /// Byte ranges of large pasted payloads. The buffer remains the original
    /// text; these ranges only affect the compact composer preview.
    pasted_ranges: Vec<PastedRange>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PastedRange {
    start: usize,
    end: usize,
    kind: PastedKind,
    original: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PastedKind {
    Text { lines: usize },
    Image,
}

/// Per-session composer draft & prompt history snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputDraft {
    pub buffer: String,
    pub cursor: usize,
    pasted_ranges: Vec<PastedRange>,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub history_draft: Option<String>,
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "heic", "tif", "tiff",
];

impl Default for InputState {
    fn default() -> Self {
        Self {
            buffer: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_index: None,
            history_draft: None,
            agent_label: "Code".to_string(),
            model_label: String::new(),
            reasoning_label: "high".to_string(),
            tick: 0,
            pasted_ranges: Vec::new(),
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
        self.reveal_paste_at_cursor(false);
        self.adjust_ranges_for_insert(self.cursor, c.len_utf8());
        self.buffer.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// Inserts `s` at the cursor and advances the cursor past it.
    pub fn insert_str(&mut self, s: &str) {
        self.reveal_paste_at_cursor(false);
        self.adjust_ranges_for_insert(self.cursor, s.len());
        self.buffer.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    /// Inserts original pasted content and marks large payloads for a compact
    /// visual token. Submitted text always comes from `buffer`, never the token.
    pub fn insert_paste(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = normalized.as_str();
        let line_count = text.lines().count().max(1);
        let should_compact = line_count >= 5 || text.chars().count() >= 240;
        let is_image = is_image_reference(text);
        let kind = if is_image {
            Some(PastedKind::Image)
        } else if should_compact {
            Some(PastedKind::Text { lines: line_count })
        } else {
            None
        };

        // When inserting a badge (e.g. PastedKind::Image or compact text), ensure
        // there is surrounding space so text typed right before or right after
        // does not fuse with the badge path or token.
        if kind.is_some() {
            let needs_leading_space = self.cursor > 0
                && self
                    .buffer
                    .chars()
                    .take(self.cursor)
                    .last()
                    .is_some_and(|c| !c.is_whitespace());
            if needs_leading_space {
                self.insert_char(' ');
            }
        }

        let start = self.cursor;
        self.insert_str(text);
        if let Some(kind) = kind {
            self.pasted_ranges.push(PastedRange {
                start,
                end: start + text.len(),
                kind,
                original: text.to_string(),
            });
            self.pasted_ranges.sort_by_key(|range| range.start);

            // Always pad with a trailing space after a badge
            self.insert_char(' ');
        }
    }

    fn adjust_ranges_for_insert(&mut self, at: usize, len: usize) {
        if len == 0 {
            return;
        }
        for range in &mut self.pasted_ranges {
            if at <= range.start {
                range.start += len;
                range.end += len;
            } else if at < range.end {
                range.end += len;
            }
        }
    }

    fn remove_range(&mut self, start: usize, end: usize) {
        if start >= end {
            return;
        }
        let removed = end - start;
        self.buffer.drain(start..end);
        let mut retained = Vec::with_capacity(self.pasted_ranges.len());
        for mut range in self.pasted_ranges.drain(..) {
            if end <= range.start {
                range.start -= removed;
                range.end -= removed;
            } else if start < range.end && end > range.start {
                let overlap_start = start.max(range.start);
                let overlap_end = end.min(range.end);
                range.end -= overlap_end - overlap_start;
                if start <= range.start {
                    range.start = start;
                }
                if range.end <= range.start {
                    continue;
                }
            }
            retained.push(range);
        }
        self.pasted_ranges = retained;
    }

    /// Editing inside a compact pasted token reveals its source text. Cursor
    /// navigation alone never changes the compact preview.
    fn reveal_paste_at_cursor(&mut self, include_end: bool) {
        self.pasted_ranges.retain(|range| {
            let inside = self.cursor > range.start
                && (self.cursor < range.end || (include_end && self.cursor == range.end));
            !inside
        });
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
    ///
    /// Defines a word boundary as whitespace: deletes everything back to and including
    /// the preceding space (ignoring punctuation so words like `foo,bar` delete in one press).
    pub fn delete_word_left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let old_cursor = self.cursor;
        let prefix = &self.buffer[..self.cursor];
        // 1. Skip trailing whitespace backwards
        let non_ws = prefix.rfind(|c: char| !c.is_whitespace());
        let end_of_chunk = match non_ws {
            Some(idx) => idx,
            None => {
                // Entire prefix is whitespace: delete it all
                self.remove_range(0, old_cursor);
                self.cursor = 0;
                return;
            }
        };
        // 2. Find start of the word/chunk: back to the nearest space (or beginning of line)
        let before_chunk = &prefix[..=end_of_chunk];
        let new_cursor = match before_chunk.rfind(char::is_whitespace) {
            Some(space_idx) => {
                let mut pos = space_idx + 1;
                while pos < self.buffer.len() && !self.buffer.is_char_boundary(pos) {
                    pos += 1;
                }
                pos
            }
            None => 0,
        };
        self.remove_range(new_cursor, old_cursor);
        self.cursor = new_cursor;
    }

    /// Deletes from the cursor back to the beginning of the line (Cmd+Backspace / Ctrl+U).
    pub fn delete_to_beginning(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.remove_range(0, self.cursor);
        self.cursor = 0;
    }

    /// Clears the entire draft, including compact paste markers.
    pub fn delete_line(&mut self) {
        self.clear();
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
        self.reveal_paste_at_cursor(true);
        self.remove_range(start, self.cursor);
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
        self.reveal_paste_at_cursor(false);
        self.remove_range(self.cursor, end);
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
        self.history_draft = None;
        self.pasted_ranges.clear();
        self.history.push(line.clone());
        Some(line)
    }

    /// Captures and resets the session-local draft and history state.
    pub fn take_draft(&mut self) -> InputDraft {
        InputDraft {
            buffer: std::mem::take(&mut self.buffer),
            cursor: std::mem::take(&mut self.cursor),
            pasted_ranges: std::mem::take(&mut self.pasted_ranges),
            history: std::mem::take(&mut self.history),
            history_index: self.history_index.take(),
            history_draft: self.history_draft.take(),
        }
    }

    /// Restores a previously captured per-session draft and history state.
    pub fn restore_draft(&mut self, draft: InputDraft) {
        self.buffer = draft.buffer;
        self.cursor = draft.cursor.min(self.buffer.len());
        self.pasted_ranges = draft.pasted_ranges;
        self.history = draft.history;
        self.history_index = draft.history_index;
        self.history_draft = draft.history_draft;
    }

    /// Seeds prompt history from persisted user turns if no local history exists yet.
    pub fn seed_history(&mut self, prompts: impl IntoIterator<Item = String>) {
        if !self.history.is_empty() {
            return;
        }
        for prompt in prompts {
            if !prompt.trim().is_empty()
                && self.history.last().map(String::as_str) != Some(prompt.as_str())
            {
                self.history.push(prompt);
            }
        }
    }

    /// Whether `Up` should rewind prompt history (at the start of the composer
    /// or while already browsing history).
    pub fn can_history_up(&self) -> bool {
        !self.history.is_empty()
            && (self.history_index.is_some() || self.buffer.is_empty() || self.cursor == 0)
    }

    /// Whether `Down` should advance forward through prompt history.
    pub fn can_history_down(&self) -> bool {
        self.history_index.is_some()
    }

    /// Navigates one step up in history, replacing the buffer with the
    /// history entry.
    pub fn history_up(&mut self) -> Option<&str> {
        if self.history.is_empty() {
            return None;
        }
        if self.history_index.is_none() {
            self.history_draft = Some(self.buffer.clone());
        }
        let idx = match self.history_index {
            None => self.history.len() - 1,
            Some(i) if i > 0 => i - 1,
            Some(i) => i,
        };
        self.history_index = Some(idx);
        self.buffer = self.history[idx].clone();
        self.pasted_ranges.clear();
        self.cursor = self.buffer.len();
        Some(&self.history[idx])
    }

    /// Navigates one step down in history. Returns `None` at the bottom of
    /// history, where the saved draft (or empty buffer) is restored.
    pub fn history_down(&mut self) -> Option<&str> {
        match self.history_index {
            None => None,
            Some(i) if i + 1 < self.history.len() => {
                let idx = i + 1;
                self.history_index = Some(idx);
                self.buffer = self.history[idx].clone();
                self.pasted_ranges.clear();
                self.cursor = self.buffer.len();
                Some(&self.history[idx])
            }
            Some(_) => {
                self.history_index = None;
                self.buffer = self.history_draft.take().unwrap_or_default();
                self.pasted_ranges.clear();
                self.cursor = self.buffer.len();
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
        self.pasted_ranges.clear();
        self.cursor = 0;
        self.history_index = None;
    }
}

fn is_image_reference(payload: &str) -> bool {
    let trimmed = payload.trim();
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.is_empty() {
        return false;
    }

    let reference = strip_surrounding_quotes(trimmed);
    let reference = if let Some((scheme, path)) = reference.split_once("://") {
        if !scheme.eq_ignore_ascii_case("file")
            && !scheme.eq_ignore_ascii_case("http")
            && !scheme.eq_ignore_ascii_case("https")
        {
            return false;
        }
        if scheme.eq_ignore_ascii_case("file") {
            path
        } else {
            reference
        }
    } else {
        reference
    };
    let path = reference.split(['?', '#']).next().unwrap_or(reference);
    let extension = path.rsplit('/').next().unwrap_or(path);
    let Some((_, extension)) = extension.rsplit_once('.') else {
        return false;
    };
    IMAGE_EXTENSIONS
        .iter()
        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
}

fn strip_surrounding_quotes(mut value: &str) -> &str {
    loop {
        let first = value.chars().next();
        let last = value.chars().next_back();
        let matching_quote = matches!(
            (first, last),
            (Some('"'), Some('"')) | (Some('\''), Some('\'')) | (Some('`'), Some('`'))
        );
        if !matching_quote || value.len() < 2 {
            return value;
        }
        value = &value[1..value.len() - 1];
        value = value.trim();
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
    /// Wraps the display projection of the input without changing the
    /// submitted buffer. The returned cursor is (row, column) in display cells.
    pub fn wrapped_input(&self, width: u16) -> (Vec<Line<'static>>, (usize, u16)) {
        let width = width.max(1);
        let mut wrapped = WrappedInput::new(width);
        if self.view_only {
            wrapped.append_text(
                VIEW_ONLY_PLACEHOLDER,
                Style::default().fg(self.theme.text_muted).bg(BOX_BG),
                None,
                0,
            );
        } else {
            let cursor = self.state.cursor.min(self.state.buffer.len());
            let mut byte = 0;
            let mut range_index = 0;
            let mut image_index = 0;
            let base_style = Style::default().fg(self.theme.text_primary).bg(BOX_BG);
            while byte < self.state.buffer.len() {
                let range = self.state.pasted_ranges.get(range_index).filter(|range| {
                    range.start == byte
                        && range.end <= self.state.buffer.len()
                        && self.state.buffer.is_char_boundary(range.end)
                        && self.state.buffer.get(range.start..range.end)
                            == Some(range.original.as_str())
                });
                if let Some(range) = range {
                    let image_number = if range.kind == PastedKind::Image {
                        image_index += 1;
                        Some(image_index)
                    } else {
                        None
                    };
                    let token = match (&range.kind, image_number) {
                        (PastedKind::Image, Some(number)) => format!("[Image {number}]"),
                        (PastedKind::Text { lines }, _) => format!("[Pasted ~{lines} lines]"),
                        (PastedKind::Image, None) => "[Image]".to_string(),
                    };
                    let token_style = Style::default()
                        .fg(PASTED_TOKEN_FG)
                        .bg(PASTED_TOKEN_BG)
                        .add_modifier(Modifier::BOLD);
                    if cursor >= range.start && cursor <= range.end {
                        wrapped.mark_cursor_here();
                    }
                    wrapped.append_text(&token, token_style, None, 0);
                    byte = range.end;
                    range_index += 1;
                    continue;
                }
                let ch = self.state.buffer[byte..].chars().next().unwrap_or_default();
                wrapped.mark_cursor_if(cursor, byte);
                wrapped.append_char(ch, base_style);
                byte += ch.len_utf8();
                wrapped.mark_cursor_if(cursor, byte);
                while self
                    .state
                    .pasted_ranges
                    .get(range_index)
                    .is_some_and(|range| range.start < byte)
                {
                    range_index += 1;
                }
            }
            wrapped.mark_cursor_if(cursor, self.state.buffer.len());
        }
        wrapped.finish()
    }

    /// Number of display rows required by the current input at this width.
    pub fn wrapped_row_count(&self, width: u16) -> usize {
        self.wrapped_input(width).0.len().max(1)
    }

    /// Builds the `<agent> · <model> · <reasoning>` subline.
    pub fn subline(&self) -> Line<'static> {
        let separator = Style::default().fg(self.theme.text_muted).bg(BOX_BG);
        let mut subline = vec![Span::styled(
            self.state.agent_label.clone(),
            Style::default()
                .fg(AGENT_NAME_COLOR)
                .add_modifier(Modifier::BOLD)
                .bg(BOX_BG),
        )];
        if !self.state.model_label.is_empty() {
            subline.push(Span::styled(" · ", separator));
            subline.push(Span::styled(
                self.state.model_label.clone(),
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD)
                    .bg(BOX_BG),
            ));
        }
        subline.push(Span::styled(" · ", separator));
        subline.push(Span::styled(
            self.state.reasoning_label.clone(),
            Style::default().fg(self.theme.warning).bg(BOX_BG),
        ));
        Line::from(subline)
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
        let content_width = area.width.saturating_sub(1 + LEFT_PAD + RIGHT_PAD);
        if content_width == 0 {
            return;
        }
        let max_x = area.x.saturating_add(area.width.saturating_sub(RIGHT_PAD));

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
        let (lines, (cursor_row, cursor_col)) = self.wrapped_input(text_area.width);
        let visible_rows = text_area.height as usize;
        let first_row = cursor_row.saturating_add(1).saturating_sub(visible_rows);
        for (row, line) in lines.iter().enumerate().skip(first_row).take(visible_rows) {
            write_line(
                buf,
                content_x,
                text_area.y + (row - first_row) as u16,
                max_x,
                line,
            );
        }

        // 4. Blinking vivid-cyan block caret at the cursor position.
        //    Blinks at ~2 Hz (visible for 16 ticks, hidden for 14 ticks out of 30 FPS).
        //    No caret is drawn while view-only.
        let caret_visible = !self.view_only && (self.state.tick % 30 < 18);
        if caret_visible {
            let cursor_visible_row = cursor_row.saturating_sub(first_row);
            if cursor_visible_row < visible_rows {
                let cursor_x = content_x.saturating_add(cursor_col);
                let cursor_y = text_area.y + cursor_visible_row as u16;
                if cursor_x < max_x {
                    let cell = &mut buf[(cursor_x, cursor_y)];
                    cell.set_symbol("█");
                    cell.set_style(
                        Style::default()
                            .fg(self.theme.accent) // vivid cyan block
                            .bg(BOX_BG),
                    );
                }
            }
        }

        // 5. Bottom row inside the card: the
        //    `<agent> · <model> · <reasoning>` subline.
        let subline_y = area.y + area.height.saturating_sub(model_height + bottom_pad);
        if subline_y > text_area.y {
            write_line(buf, content_x, subline_y, max_x, &self.subline());
        }
    }
}

struct WrappedInput {
    rows: Vec<Vec<Span<'static>>>,
    width: u16,
    col: u16,
    cursor: Option<(usize, u16)>,
}

impl WrappedInput {
    fn new(width: u16) -> Self {
        Self {
            rows: vec![Vec::new()],
            width: width.max(1),
            col: 0,
            cursor: None,
        }
    }

    fn next_row(&mut self) {
        self.rows.push(Vec::new());
        self.col = 0;
    }

    fn mark_cursor_if(&mut self, cursor: usize, byte: usize) {
        if cursor == byte {
            if self.col >= self.width {
                self.next_row();
            }
            self.cursor = Some((self.rows.len() - 1, self.col));
        }
    }

    fn mark_cursor_here(&mut self) {
        if self.col >= self.width {
            self.next_row();
        }
        self.cursor = Some((self.rows.len() - 1, self.col));
    }

    fn append_text(&mut self, text: &str, style: Style, cursor: Option<usize>, byte_start: usize) {
        let mut byte = byte_start;
        for ch in text.chars() {
            if let Some(cursor) = cursor {
                self.mark_cursor_if(cursor, byte);
            }
            if ch == '\n' {
                self.next_row();
                byte += ch.len_utf8();
                if let Some(cursor) = cursor {
                    self.mark_cursor_if(cursor, byte);
                }
                continue;
            }
            self.append_char(ch, style);
            byte += ch.len_utf8();
            if let Some(cursor) = cursor {
                self.mark_cursor_if(cursor, byte);
            }
        }
    }

    fn append_char(&mut self, ch: char, style: Style) {
        if ch == '\r' {
            return;
        }
        if ch == '\n' {
            self.next_row();
            return;
        }
        if ch == '\t' {
            for _ in 0..4 {
                self.append_char(' ', style);
            }
            return;
        }
        let glyph = ch.to_string();
        let glyph_width = Span::raw(glyph.as_str()).width().max(1) as u16;
        if self.col > 0 && self.col.saturating_add(glyph_width) > self.width {
            self.next_row();
        }
        self.rows
            .last_mut()
            .expect("wrapped input always has a row")
            .push(Span::styled(glyph, style));
        self.col = self.col.saturating_add(glyph_width);
    }

    fn finish(mut self) -> (Vec<Line<'static>>, (usize, u16)) {
        if self.col >= self.width {
            self.next_row();
        }
        let cursor = self.cursor.unwrap_or((self.rows.len() - 1, self.col));
        let lines = self.rows.into_iter().map(Line::from).collect();
        (lines, cursor)
    }
}

/// Writes `line` into `buf` starting at column `x` on row `y`, never writing
/// past `max_x`. The card's surface background (`BOX_BG`) is preserved:
/// span styles only overlay their foreground/modifier onto the existing cell.
fn write_line(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, line: &Line<'_>) {
    for span in line.spans.iter() {
        for ch in span.content.chars() {
            if ch.is_control() {
                continue;
            }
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
