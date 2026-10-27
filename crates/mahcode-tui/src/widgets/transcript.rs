//! Auto-scrolling chat viewport.
//!
//! [`TranscriptWidget`] renders the full transcript viewport: user messages,
//! assistant messages with Markdown content, inline thinking accordions and
//! tool cards, and amber Overseer poke banners. [`TranscriptState`] tracks
//! the scroll offset and auto-scroll-to-bottom behavior.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Widget};

use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;
use crate::widgets::thinking::{ThinkingState, ThinkingWidget};
use crate::widgets::tool_card::{ToolCardState, ToolCardWidget};

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod transcript_tests;

/// One item in the transcript.
#[derive(Clone, Debug)]
pub enum TranscriptItem {
    /// A user message.
    User(String),
    /// An assistant message with optional thinking and tool calls.
    Assistant {
        content: String,
        thinking: Option<ThinkingState>,
        tools: Vec<ToolCardState>,
    },
    /// An Overseer poke banner (recipe + action + content).
    OverseerPoke {
        recipe: String,
        action: String,
        content: String,
    },
    /// A system message or hint (for example an unknown slash command
    /// suggestion).
    System(String),
}

/// State for the transcript viewport.
#[derive(Clone, Debug, Default)]
pub struct TranscriptState {
    /// The transcript items, oldest first.
    pub items: Vec<TranscriptItem>,
    /// Vertical scroll offset in rendered lines.
    pub scroll_offset: u16,
    /// Whether the viewport auto-scrolls to the bottom.
    pub auto_scroll: bool,
}

impl TranscriptState {
    /// Creates an empty transcript state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an item to the transcript. When auto-scroll is enabled the
    /// offset is moved to the end on the next render.
    pub fn push(&mut self, item: TranscriptItem) {
        self.items.push(item);
        if self.auto_scroll {
            self.scroll_offset = u16::MAX;
        }
    }

    /// Returns the transcript items, oldest first.
    pub fn items(&self) -> &[TranscriptItem] {
        &self.items
    }

    /// Returns the current scroll offset.
    pub fn scroll_offset(&self) -> u16 {
        self.scroll_offset
    }

    /// Returns whether auto-scroll to bottom is enabled.
    pub fn auto_scroll(&self) -> bool {
        self.auto_scroll
    }

    /// Scrolls the viewport up by `lines` lines, clamped at zero.
    pub fn scroll_up(&mut self, lines: u16) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
    }

    /// Scrolls the viewport down by `lines` lines; clamped at render time.
    pub fn scroll_down(&mut self, lines: u16) {
        self.scroll_offset = self.scroll_offset.saturating_add(lines);
    }

    /// Scrolls the viewport to the bottom.
    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = u16::MAX;
    }

    /// Enables or disables auto-scroll to bottom.
    pub fn set_auto_scroll(&mut self, enabled: bool) {
        self.auto_scroll = enabled;
    }

    /// Removes all items and resets the scroll offset.
    pub fn clear(&mut self) {
        self.items.clear();
        self.scroll_offset = 0;
    }

    /// Replaces the item at `index` when it exists, otherwise appends it.
    ///
    /// Used to stream a transcript item (for example an in-progress assistant
    /// message) in place instead of appending a new item for every delta.
    pub fn replace_at(&mut self, index: usize, item: TranscriptItem) {
        if index < self.items.len() {
            self.items[index] = item;
        } else {
            self.push(item);
        }
    }
}

/// High-contrast color used for the whole text of user messages, so they
/// stand out from assistant output without a clunky `"You"` header.
const USER_MESSAGE_COLOR: Color = Color::Rgb(147, 197, 253);

/// Subtle prefix printed before each user message.
const USER_MESSAGE_PREFIX: &str = "› ";

/// The transcript viewport widget.
pub struct TranscriptWidget<'a> {
    /// The transcript state (mutable so renders can normalize scrolling).
    pub state: &'a mut TranscriptState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Markdown renderer used for message content.
    pub renderer: &'a MarkdownRenderer,
    /// Viewport width in columns (used to wrap Markdown).
    pub width: u16,
}

impl<'a> TranscriptWidget<'a> {
    /// Renders the whole transcript into lines at `width` inner columns,
    /// without an outer block. Used by [`Widget::render`].
    fn build_lines(&self, width: u16) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = Vec::new();

        for (index, item) in self.state.items.iter().enumerate() {
            if index > 0 {
                lines.push(Line::from(""));
            }
            match item {
                TranscriptItem::User(content) => {
                    let user_style = Style::default()
                        .fg(USER_MESSAGE_COLOR)
                        .add_modifier(Modifier::BOLD);
                    lines.push(Span::styled(USER_MESSAGE_PREFIX, user_style).into());
                    lines.extend(self.user_message_lines(content, width));
                }
                TranscriptItem::Assistant {
                    content,
                    thinking,
                    tools,
                } => {
                    if !content.trim().is_empty() {
                        lines.extend(self.markdown_lines(content, width));
                    }
                    if let Some(thinking_state) = thinking {
                        lines.extend(
                            ThinkingWidget {
                                state: thinking_state,
                                theme: self.theme,
                                renderer: self.renderer,
                            }
                            .render_lines(width),
                        );
                    }
                    for tool in tools {
                        lines.extend(
                            ToolCardWidget {
                                state: tool,
                                theme: self.theme,
                                renderer: self.renderer,
                            }
                            .render_lines(width),
                        );
                    }
                }
                TranscriptItem::OverseerPoke {
                    recipe,
                    action,
                    content,
                } => {
                    lines.push(
                        Span::styled(
                            format!(
                                "⚡ Overseer: {} — {}",
                                recipe, action
                            ),
                            Style::default()
                                .fg(self.theme.warning)
                                .add_modifier(Modifier::BOLD),
                        )
                        .into(),
                    );
                    lines.extend(self.markdown_lines(content, width));
                }
                TranscriptItem::System(hint) => {
                    lines.push(
                        Span::styled(
                            hint.clone(),
                            Style::default().fg(self.theme.text_muted),
                        )
                        .into(),
                    );
                }
            }
        }

        lines
    }

    /// Renders Markdown content into lines at `width` columns.
    fn markdown_lines(&self, content: &str, width: u16) -> Vec<Line<'static>> {
        if content.trim().is_empty() {
            return Vec::new();
        }
        self.renderer.render(content, self.theme, width).lines
    }

    /// Renders Markdown content into lines where every span is restyled to
    /// the user message color, so the whole message reads in one distinct,
    /// high-contrast voice.
    fn user_message_lines(&self, content: &str, width: u16) -> Vec<Line<'static>> {
        if content.trim().is_empty() {
            return Vec::new();
        }
        self.renderer
            .render(content, self.theme, width)
            .lines
            .into_iter()
            .map(|line| {
                Line::from(
                    line.spans
                        .into_iter()
                        .map(|mut span| {
                            span.style.fg = Some(USER_MESSAGE_COLOR);
                            span
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect()
    }
}

impl<'a> Widget for TranscriptWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(self.theme.border)
            .title("Transcript");
        let inner = block.inner(area);
        let lines = self.build_lines(inner.width);
        let total = lines.len() as u16;
        let max_scroll = total.saturating_sub(inner.height);

        if self.state.auto_scroll {
            self.state.scroll_offset = max_scroll;
        } else {
            self.state.scroll_offset = self.state.scroll_offset.min(max_scroll);
        }

        let visible: Vec<Line<'static>> = lines
            .into_iter()
            .skip(self.state.scroll_offset as usize)
            .take(inner.height as usize)
            .collect();

        Paragraph::new(Text::from(visible))
            .block(block)
            .render(area, buf);
    }
}
