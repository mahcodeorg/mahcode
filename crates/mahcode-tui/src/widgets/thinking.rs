//! Collapsible chain-of-thought drawer with a live braille spinner.
//!
//! [`ThinkingWidget`] renders a header bar with a spinning braille indicator,
//! an elapsed-time timer, and — when expanded — the model's chain-of-thought
//! content rendered as Markdown below the header. Once thinking completes the
//! header shows a `Thought for Xs` summary.

use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;

#[cfg(test)]
#[path = "thinking_tests.rs"]
mod thinking_tests;

/// Braille spinner animation frames (OpenCode style).
const SPINNER_FRAMES: &str = "⠋⠙⠹⠸⠼⠴⠶⠵";

/// Milliseconds spent on each spinner frame.
const SPINNER_FRAME_MS: u128 = 80;

/// State for the thinking accordion.
#[derive(Clone, Debug)]
pub struct ThinkingState {
    /// The chain-of-thought content.
    pub thinking: String,
    /// Whether the model is still thinking.
    pub is_active: bool,
    /// When thinking started.
    pub start_time: Instant,
    /// Final duration once thinking completed (`None` while active).
    pub duration: Option<Duration>,
    /// Whether the drawer is expanded.
    pub is_expanded: bool,
}

impl Default for ThinkingState {
    fn default() -> Self {
        Self {
            thinking: String::new(),
            is_active: false,
            start_time: Instant::now(),
            duration: None,
            is_expanded: false,
        }
    }
}

impl ThinkingState {
    /// Starts a new thinking session with the given initial content, drawn
    /// expanded.
    pub fn new(thinking: impl Into<String>) -> Self {
        Self {
            thinking: thinking.into(),
            is_active: true,
            start_time: Instant::now(),
            duration: None,
            is_expanded: true,
        }
    }

    /// Marks the thinking session as completed, recording its duration.
    pub fn finish(mut self) -> Self {
        self.is_active = false;
        self.duration = Some(self.start_time.elapsed());
        self
    }

    /// Toggles the expanded/collapsed state of the drawer.
    pub fn toggle_expand(&mut self) {
        self.is_expanded = !self.is_expanded;
    }

    /// Returns how long the session has been running.
    pub fn elapsed(&self) -> Duration {
        self.duration.unwrap_or_else(|| self.start_time.elapsed())
    }

    /// Returns a human-readable elapsed string (`2s`, `1m 3s`, ...).
    pub fn elapsed_text(&self) -> String {
        let total = self.elapsed().as_secs();
        let minutes = total / 60;
        let seconds = total % 60;
        if minutes > 0 {
            format!("{minutes}m {seconds}s")
        } else {
            format!("{seconds}s")
        }
    }

    /// Returns the spinner frame to show based on elapsed time.
    fn spinner_frame(&self) -> char {
        let frames = SPINNER_FRAMES.chars().count() as u128;
        let idx = (self.elapsed().as_millis() / SPINNER_FRAME_MS) % frames;
        SPINNER_FRAMES.chars().nth(idx as usize).unwrap_or('⠋')
    }
}

/// A collapsible chain-of-thought drawer widget.
pub struct ThinkingWidget<'a> {
    /// The widget's mutable state.
    pub state: &'a ThinkingState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Markdown renderer used for the expanded drawer content.
    pub renderer: &'a MarkdownRenderer,
}

impl<'a> ThinkingWidget<'a> {
    /// Renders the widget into lines at `width` inner columns, without an
    /// outer block. Used by [`Widget::render`] and by the transcript widget
    /// for inline rendering.
    pub fn render_lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines = vec![self.header_line()];

        if self.state.is_expanded && !self.state.thinking.trim().is_empty() {
            lines.push(Line::from(""));
            let text = self
                .renderer
                .render(&self.state.thinking, self.theme, width);
            lines.extend(text.lines);
        }

        lines
    }

    /// The header bar: spinner (or check mark when done), label, and timer.
    fn header_line(&self) -> Line<'static> {
        let mut spans: Vec<Span<'static>> = Vec::new();

        if self.state.is_active {
            spans.push(Span::styled(
                format!("{} ", self.state.spinner_frame()),
                Style::default().fg(self.theme.accent),
            ));
            spans.push(Span::styled(
                "Thinking",
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                format!("  {}", self.state.elapsed_text()),
                Style::default().fg(self.theme.text_muted),
            ));
        } else {
            spans.push(Span::styled(
                "✓ ",
                Style::default().fg(self.theme.success),
            ));
            spans.push(Span::styled(
                "Thought",
                Style::default()
                    .fg(self.theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ));
            if self.state.duration.is_some() {
                spans.push(Span::styled(
                    format!(" for {}", self.state.elapsed_text()),
                    Style::default().fg(self.theme.text_muted),
                ));
            }
        }

        Line::from(spans)
    }
}

impl<'a> Widget for ThinkingWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let border_style = if self.state.is_active {
            self.theme.border_active
        } else {
            self.theme.border
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(border_style);
        let inner_width = area.width.saturating_sub(2);
        let lines = self.render_lines(inner_width);
        Paragraph::new(Text::from(lines))
            .block(block)
            .render(area, buf);
    }
}

