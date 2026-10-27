//! Auto-scrolling chat viewport.
//!
//! [`TranscriptWidget`] renders the full transcript viewport: user messages,
//! assistant messages with Markdown content, inline thinking indicators and
//! tool cards, and amber Overseer poke banners. [`TranscriptState`] tracks
//! the scroll offset and auto-scroll-to-bottom behavior.
//!
//! User messages render in their own card: a dark surface (`#121214`) with a
//! single magenta left border (`rgb(217, 70, 239)`), no `"You"` header, no
//! `>` prefix, and the text starting two columns from the left bar. While a
//! turn's thinking trace is active a yellow `+ Thought · {duration}`
//! indicator renders above the assistant's Markdown output, and once the
//! turn completes a `<Agent> · <Model> · {duration}s` footer renders below
//! it.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use crate::markdown::MarkdownRenderer;
use crate::theme::TuiTheme;
use crate::widgets::thinking::ThinkingState;
use crate::widgets::tool_card::{ToolCardState, ToolCardWidget};

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod transcript_tests;

/// One item in the transcript.
#[derive(Clone, Debug)]
pub enum TranscriptItem {
    /// A user message.
    User(String),
    /// A user message queued while a turn is running: rendered immediately
    /// with a `[Queued]` badge alongside the text, and editable or
    /// cancellable before it is dispatched.
    QueuedUser {
        text: String,
        id: usize,
    },
    /// An assistant message with optional thinking and tool calls.
    ///
    /// `duration` is `None` while the turn is still streaming and `Some`
    /// once [`crate::app::SystemEvent::TurnCompleted`] finalized it.
    Assistant {
        content: String,
        thinking: Option<ThinkingState>,
        tools: Vec<ToolCardState>,
        duration: Option<Duration>,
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

/// Outcome of a mouse left-click inside the [`TranscriptWidget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TranscriptClick {
    /// Toggled the thinking block on the assistant item at `item_index`.
    ThinkingToggled(usize),
    /// Clicked a spawned subagent card (`spawn_agent` / `subagent`).
    SubagentClicked {
        agent_name: String,
        prompt: Option<String>,
        output: Option<String>,
        is_error: bool,
        completed: bool,
        ordinal: usize,
    },
}

/// State for the transcript viewport.
#[derive(Debug, Default)]
pub struct TranscriptState {
    /// The transcript items, oldest first.
    pub items: Vec<TranscriptItem>,
    /// Index of the selected item in `items` (set externally, e.g. by the
    /// user selecting a message). `None` falls back to the last item.
    pub selected: Option<usize>,
    /// Vertical scroll offset in rendered lines.
    pub scroll_offset: u16,
    /// Whether the viewport auto-scrolls to the bottom.
    pub auto_scroll: bool,
    /// Total rendered height of all content in lines (updated at render
    /// time), used to detect when a manual scroll-down reaches the bottom.
    ///
    /// Stored in an [`AtomicU16`] so [`TranscriptWidget::render`] can update
    /// it even though [`App::render`] borrows the app immutably (`AtomicU16`
    /// is `Sync`, unlike [`Cell`]).
    pub content_height: AtomicU16,
    /// Viewport height in lines from the last render pass (updated at
    /// render time), used together with `content_height` to detect the
    /// bottom of the scrollable area.
    ///
    /// Stored in an [`AtomicU16`] for the same reason as `content_height`.
    pub viewport_height: AtomicU16,
    /// Viewport width in columns from the last render pass.
    pub viewport_width: AtomicU16,
    /// Viewport left column from the last render pass.
    pub viewport_x: AtomicU16,
    /// Viewport top row from the last render pass.
    pub viewport_y: AtomicU16,
}

impl Clone for TranscriptState {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            selected: self.selected,
            scroll_offset: self.scroll_offset,
            auto_scroll: self.auto_scroll,
            content_height: AtomicU16::new(self.content_height.load(Ordering::Relaxed)),
            viewport_height: AtomicU16::new(self.viewport_height.load(Ordering::Relaxed)),
            viewport_width: AtomicU16::new(self.viewport_width.load(Ordering::Relaxed)),
            viewport_x: AtomicU16::new(self.viewport_x.load(Ordering::Relaxed)),
            viewport_y: AtomicU16::new(self.viewport_y.load(Ordering::Relaxed)),
        }
    }
}

impl TranscriptState {
    /// Creates an empty transcript state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an item to the transcript. When auto-scroll is enabled (or the
    /// rendered viewport is already at the bottom of the transcript) the
    /// offset is pinned to the end on the next render.
    pub fn push(&mut self, item: TranscriptItem) {
        let vh = self.viewport_height.load(Ordering::Relaxed);
        let max_scroll = self.content_height.load(Ordering::Relaxed).saturating_sub(vh);
        if self.auto_scroll || (vh > 0 && self.scroll_offset >= max_scroll) {
            self.auto_scroll = true;
            self.scroll_offset = u16::MAX;
        }
        self.items.push(item);
    }

    /// Returns the transcript items, oldest first.
    pub fn items(&self) -> &[TranscriptItem] {
        &self.items
    }

    /// Returns the selected transcript item: the item at [`Self::selected`]
    /// when set and in range, otherwise the last item (oldest-to-newest).
    /// `None` when the transcript is empty.
    pub fn selected_message(&self) -> Option<&TranscriptItem> {
        self.selected
            .and_then(|index| self.items.get(index))
            .or_else(|| self.items.last())
    }

    /// Returns the current scroll offset.
    pub fn scroll_offset(&self) -> u16 {
        self.scroll_offset
    }

    /// Returns whether auto-scroll to bottom is enabled.
    pub fn auto_scroll(&self) -> bool {
        self.auto_scroll
    }

    /// Scrolls the viewport up by `lines` lines toward the top (`0`).
    ///
    /// When auto-scroll is active (or `scroll_offset` still holds the
    /// `u16::MAX` sentinel), the first upward step anchors at `max_scroll`
    /// (`content_height - viewport_height`) and subtracts `lines`. Subsequent
    /// calls continue subtracting `lines` from the current `scroll_offset` so
    /// the user can scroll all the way to the very top (`scroll_offset == 0`).
    pub fn scroll_up(&mut self, lines: u16) {
        let max_scroll = self
            .content_height
            .load(Ordering::Relaxed)
            .saturating_sub(self.viewport_height.load(Ordering::Relaxed));
        let base = if self.auto_scroll || self.scroll_offset > max_scroll {
            max_scroll
        } else {
            self.scroll_offset
        };
        self.scroll_offset = base.saturating_sub(lines);
        self.auto_scroll = false;
    }

    /// Scrolls the viewport down by `lines` lines; clamped at render time.
    ///
    /// When the scroll reaches the very bottom of the content, auto-scroll
    /// is re-enabled so new output keeps pushing the viewport down.
    pub fn scroll_down(&mut self, lines: u16) {
        let max_scroll = self
            .content_height
            .load(Ordering::Relaxed)
            .saturating_sub(self.viewport_height.load(Ordering::Relaxed));
        let base = if self.auto_scroll || self.scroll_offset > max_scroll {
            max_scroll
        } else {
            self.scroll_offset
        };
        self.scroll_offset = base.saturating_add(lines).min(max_scroll);
        if self.scroll_offset >= max_scroll {
            self.auto_scroll = true;
        }
    }

    /// Scrolls the viewport to the bottom.
    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = u16::MAX;
        self.auto_scroll = true;
    }

    /// Enables or disables auto-scroll to bottom.
    pub fn set_auto_scroll(&mut self, enabled: bool) {
        self.auto_scroll = enabled;
    }

    /// Removes all items, resets the scroll offset, and re-enables auto-scroll.
    pub fn clear(&mut self) {
        self.items.clear();
        self.scroll_offset = 0;
        self.auto_scroll = true;
        self.content_height.store(0, Ordering::Relaxed);
        self.viewport_height.store(0, Ordering::Relaxed);
    }

    /// Replaces the item at `index` when it exists, otherwise appends it.
    ///
    /// Used to stream a transcript item (for example an in-progress assistant
    /// message) in place instead of appending a new item for every delta.
    /// Keeps the viewport pinned to the bottom whenever auto-scroll is active
    /// or the user is already at the end of the transcript.
    pub fn replace_at(&mut self, index: usize, item: TranscriptItem) {
        if index < self.items.len() {
            let vh = self.viewport_height.load(Ordering::Relaxed);
            let max_scroll = self.content_height.load(Ordering::Relaxed).saturating_sub(vh);
            if self.auto_scroll || (vh > 0 && self.scroll_offset >= max_scroll) {
                self.auto_scroll = true;
                self.scroll_offset = u16::MAX;
            }
            self.items[index] = item;
        } else {
            self.push(item);
        }
    }
}

/// Magenta left border of user-message cards (`rgb(217, 70, 239)`).
const USER_CARD_BORDER: Color = Color::Rgb(217, 70, 239);
/// Dark surface background of user-message cards (`#121214`).
const USER_CARD_BG: Color = Color::Rgb(18, 18, 20);
/// Yellow thinking indicator (`rgb(234, 179, 8)`).
const THINKING_INDICATOR: Color = Color::Rgb(234, 179, 8);

/// One rendered group of lines: either one transcript item's lines or a
/// blank separator row between items.
struct RenderGroup<'a> {
    /// `None` for a blank separator row.
    item: Option<&'a TranscriptItem>,
    /// The pre-rendered lines of the group, already wrapped to `width`.
    lines: Vec<Line<'static>>,
}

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
    /// Agent name rendered in the turn footer (magenta bold).
    pub agent_label: &'a str,
    /// Model name rendered in the turn footer (text primary).
    pub model_label: &'a str,
}

impl<'a> TranscriptWidget<'a> {
    /// Renders one transcript item into lines at `width` inner columns,
    /// without an outer block.
    fn item_lines(&self, item: &TranscriptItem, width: u16) -> Vec<Line<'static>> {
        match item {
            TranscriptItem::User(content) => {
                if content.trim().is_empty() {
                    return Vec::new();
                }
                // Two columns are reserved for the gap between the magenta
                // left bar and the text.
                let text_width = width.saturating_sub(2);
                // Pad the item with a blank line above and below so the card's
                // top/bottom padding occupies physical rows in the layout
                // math (`content_height`) and the rendered output matches.
                let mut lines = vec![Line::from("")];
                lines.extend(
                    self.markdown_lines(content, text_width)
                        .into_iter()
                        .map(|line| {
                            Line::from(
                                line.spans
                                    .into_iter()
                                    .map(|mut span| {
                                        // User text inherits the card's surface
                                        // background; only the foreground is
                                        // restyled.
                                        span.style.fg = Some(self.theme.text_primary);
                                        span.style.bg = None;
                                        span
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        })
                        .collect::<Vec<_>>(),
                );
                lines.push(Line::from(""));
                lines
            }
            TranscriptItem::QueuedUser { text, .. } => {
                if text.trim().is_empty() {
                    return Vec::new();
                }
                // Two columns are reserved for the gap between the magenta
                // left bar and the text.
                let text_width = width.saturating_sub(2);
                let mut lines = vec![Line::from("")];
                let mut first = true;
                for mut line in self.markdown_lines(text, text_width) {
                    if first {
                        line.spans.insert(
                            0,
                            Span::styled(
                                "[Queued] ",
                                Style::default()
                                    .fg(self.theme.warning)
                                    .add_modifier(Modifier::BOLD),
                            ),
                        );
                        first = false;
                    }
                    lines.push(line);
                }
                lines.push(Line::from(""));
                lines
            }
            TranscriptItem::Assistant {
                content,
                thinking,
                tools,
                duration,
            } => {
                let mut lines = Vec::new();
                // Reserve 3 columns (1 left margin + 2 right margin) so lines
                // never clip at the right edge of the viewport.
                let inner_w = width.saturating_sub(3).max(1);

                // Render the thinking header and optional expanded body whenever
                // a thinking trace exists (both while active and after completion,
                // matching OpenCode's persistent ReasoningPart / ThoughtEntry).
                if let Some(thinking) = thinking.as_ref().filter(|t| {
                    t.is_active || !t.thinking.trim().is_empty()
                }) {
                    let elapsed = thinking.opencode_duration_text();
                    let prefix = if thinking.transcript_expanded {
                        "-"
                    } else {
                        "+"
                    };
                    let header_text = format!("{prefix} Thought · {elapsed}");
                    let mut header_spans = vec![Span::styled(
                        header_text.clone(),
                        Style::default()
                            .fg(THINKING_INDICATOR)
                            .add_modifier(Modifier::BOLD),
                    )];
                    if !thinking.transcript_expanded {
                        if let Some(preview_span) = self.thinking_preview_span(
                            &thinking.thinking,
                            header_text.chars().count(),
                            inner_w,
                        ) {
                            header_spans.push(preview_span);
                        }
                    }
                    lines.push(Line::from(header_spans));
                    if thinking.transcript_expanded && !thinking.thinking.trim().is_empty() {
                        lines.push(Line::from(""));
                        let body_width = inner_w.saturating_sub(5).max(12) as usize;
                        let border_style = Style::default().fg(Color::Rgb(58, 58, 66));
                        let thought_text_style = Style::default().fg(Color::Rgb(150, 150, 160));
                        for raw_line in thinking.thinking.trim().split('\n') {
                            if raw_line.trim().is_empty() {
                                lines.push(Line::from(vec![Span::styled(
                                    " │  ".to_string(),
                                    border_style,
                                )]));
                            } else {
                                for wrapped in wrap_plain_line(raw_line, body_width) {
                                    lines.push(Line::from(vec![
                                        Span::styled(" │  ".to_string(), border_style),
                                        Span::styled(wrapped, thought_text_style),
                                    ]));
                                }
                            }
                        }
                    }
                }

                if !content.trim().is_empty() {
                    if !lines.is_empty() {
                        // Blank separator between the thinking block and
                        // the assistant Markdown so they do not collide.
                        lines.push(Line::from(""));
                    }
                    lines.extend(self.markdown_lines(content, inner_w));
                }

                if !tools.is_empty() {
                    if !lines.is_empty() {
                        // Blank separator between thinking / assistant Markdown
                        // and the first tool card.
                        lines.push(Line::from(""));
                    }
                    for (index, tool) in tools.iter().enumerate() {
                        if index > 0 {
                            // Blank separator between multiple tool cards.
                            lines.push(Line::from(""));
                        }
                        lines.extend(
                            ToolCardWidget {
                                state: tool,
                                theme: self.theme,
                                renderer: self.renderer,
                            }
                            .render_lines(inner_w),
                        );
                    }
                }
                // Turn footer only once the turn has completed.
                if let Some(duration) = duration {
                    lines.push(Line::from(""));
                    lines.push(self.turn_footer(*duration));
                    lines.push(Line::from(""));
                }
                lines
            }
            TranscriptItem::OverseerPoke {
                recipe,
                action,
                content,
            } => {
                let inner_w = width.saturating_sub(3).max(1);
                let mut lines = Vec::new();
                lines.push(
                    Span::styled(
                        format!("⚡ Overseer: {} — {}", recipe, action),
                        Style::default()
                            .fg(self.theme.warning)
                            .add_modifier(Modifier::BOLD),
                    )
                    .into(),
                );
                lines.extend(self.markdown_lines(content, inner_w));
                lines
            }
            TranscriptItem::System(hint) => {
                let inner_w = width.saturating_sub(3).max(1);
                let base = Style::default().fg(if hint.starts_with("Error:") {
                    self.theme.danger
                } else {
                    self.theme.text_muted
                });
                self.markdown_lines(hint, inner_w)
                    .into_iter()
                    .map(|line| {
                        Line::from(
                            line.spans
                                .into_iter()
                                .map(|mut span| {
                                    span.style.fg = base.fg;
                                    span.style.bg = None;
                                    span
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect()
            }
        }
    }

    /// Builds a dimmed gray inline preview span of the latest up-to-200
    /// characters of `raw` (`"   [ ...<tail>]"`), clamped to fit within `width`.
    fn thinking_preview_span(
        &self,
        raw: &str,
        header_len: usize,
        width: u16,
    ) -> Option<Span<'static>> {
        let flattened: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if flattened.is_empty() {
            return None;
        }
        let avail = (width as usize).saturating_sub(header_len.saturating_add(11));
        if avail < 6 {
            return None;
        }
        let max_avail = avail.min(200);
        let chars: Vec<char> = flattened.chars().collect();
        let tail: String = if chars.len() > max_avail {
            chars[chars.len() - max_avail..].iter().collect()
        } else {
            flattened
        };
        Some(Span::styled(
            format!("   [ ...{tail}]"),
            Style::default()
                .fg(self.theme.text_muted)
                .add_modifier(Modifier::DIM),
        ))
    }

    /// Toggles expansion of a thinking block when the user left-clicks at
    /// terminal coordinates `(col, row)`. Returns `Some(item_index)` when an
    /// assistant item's thinking block was toggled.
    pub fn handle_click(&mut self, col: u16, row: u16) -> Option<usize> {
        match self.handle_click_action(col, row) {
            Some(TranscriptClick::ThinkingToggled(idx)) => Some(idx),
            _ => None,
        }
    }

    /// Handles a mouse left-click at `(col, row)` inside the transcript:
    /// toggles thinking blocks (`+ Thought` / `- Thought`) or activates a
    /// clicked subagent delegation block (`spawn_agent` / `subagent`).
    pub fn handle_click_action(&mut self, col: u16, row: u16) -> Option<TranscriptClick> {
        let vx = self.state.viewport_x.load(Ordering::Relaxed);
        let vy = self.state.viewport_y.load(Ordering::Relaxed);
        let vw = {
            let w = self.state.viewport_width.load(Ordering::Relaxed);
            if w == 0 { self.width.max(80) } else { w }
        };
        let vh = {
            let h = self.state.viewport_height.load(Ordering::Relaxed);
            if h == 0 { 40 } else { h }
        };
        if row < vy || row >= vy.saturating_add(vh) || col < vx || col >= vx.saturating_add(vw) {
            return None;
        }
        let total = self.content_height(vw);
        let max_scroll = total.saturating_sub(vh);
        let offset = if self.state.auto_scroll {
            max_scroll
        } else {
            self.state.scroll_offset.min(max_scroll)
        };
        let target_line = offset.saturating_add(row.saturating_sub(vy));
        let inner_w = vw.saturating_sub(3).max(1);

        let mut current_line: u16 = 0;
        let mut subagent_ordinal: usize = 0;
        let len = self.state.items.len();
        for index in 0..len {
            if index > 0 {
                current_line = current_line.saturating_add(1);
            }
            let item_lines = self.item_lines(&self.state.items[index], vw);
            if item_lines.is_empty() {
                continue;
            }
            let item_height = item_lines.len() as u16;
            if target_line >= current_line && target_line < current_line.saturating_add(item_height)
            {
                let rel_line = (target_line - current_line) as usize;
                let mut cursor = 0usize;
                let mut toggle_thinking = false;
                let mut clicked_subagent = None;

                if let TranscriptItem::Assistant {
                    content,
                    thinking,
                    tools,
                    ..
                } = &self.state.items[index]
                {
                    if let Some(t) = thinking.as_ref().filter(|t| {
                        t.is_active || !t.thinking.trim().is_empty()
                    }) {
                        let thinking_rows = if t.transcript_expanded
                            && !t.thinking.trim().is_empty()
                        {
                            let bw = inner_w.saturating_sub(5).max(12) as usize;
                            let body_rows: usize = t
                                .thinking
                                .trim()
                                .split('\n')
                                .map(|l| {
                                    if l.trim().is_empty() {
                                        1
                                    } else {
                                        wrap_plain_line(l, bw).len()
                                    }
                                })
                                .sum();
                            2 + body_rows
                        } else {
                            1
                        };
                        if rel_line < thinking_rows {
                            toggle_thinking = true;
                        }
                        cursor += thinking_rows;
                    }
                    if !toggle_thinking && !content.trim().is_empty() {
                        if cursor > 0 {
                            cursor += 1;
                        }
                        cursor += self.markdown_lines(content, inner_w).len();
                    }
                    if !toggle_thinking && !tools.is_empty() {
                        if cursor > 0 {
                            cursor += 1;
                        }
                        for (t_idx, tool) in tools.iter().enumerate() {
                            if t_idx > 0 {
                                cursor += 1;
                            }
                            let t_rows = ToolCardWidget {
                                state: tool,
                                theme: self.theme,
                                renderer: self.renderer,
                            }
                            .render_lines(inner_w)
                            .len();
                            let is_subagent =
                                matches!(tool.tool_name.as_str(), "subagent" | "spawn_agent");
                            if is_subagent && rel_line >= cursor && rel_line < cursor + t_rows {
                                clicked_subagent = Some(TranscriptClick::SubagentClicked {
                                    agent_name: tool.subagent_name().to_string(),
                                    prompt: tool.subagent_prompt().map(str::to_string),
                                    output: tool.output.clone(),
                                    is_error: tool.is_error,
                                    completed: tool.completed || tool.output.is_some(),
                                    ordinal: subagent_ordinal,
                                });
                                break;
                            }
                            if is_subagent {
                                subagent_ordinal += 1;
                            }
                            cursor += t_rows;
                        }
                    }
                }

                if toggle_thinking {
                    if let TranscriptItem::Assistant {
                        thinking: Some(thinking),
                        ..
                    } = &mut self.state.items[index]
                    {
                        thinking.toggle_expand();
                        return Some(TranscriptClick::ThinkingToggled(index));
                    }
                }
                return clicked_subagent;
            }
            if let TranscriptItem::Assistant { tools, .. } = &self.state.items[index] {
                subagent_ordinal += tools
                    .iter()
                    .filter(|t| matches!(t.tool_name.as_str(), "subagent" | "spawn_agent"))
                    .count();
            }
            current_line = current_line.saturating_add(item_height);
        }
        None
    }

    /// The turn footer: `<Agent> · <Model> · {duration}s`.
    fn turn_footer(&self, duration: Duration) -> Line<'static> {
        let secs = duration.as_secs_f64();
        let muted = Style::default().fg(self.theme.text_muted);
        Line::from(vec![
            Span::styled(
                self.agent_label.to_string(),
                Style::default()
                    .fg(USER_CARD_BORDER)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · ".to_string(), muted),
            Span::styled(
                self.model_label.to_string(),
                Style::default().fg(self.theme.text_primary),
            ),
            Span::styled(" · ".to_string(), muted),
            Span::styled(format!("{secs:.1}s"), muted),
        ])
    }

    /// Renders Markdown content into lines at `width` columns.
    fn markdown_lines(&self, content: &str, width: u16) -> Vec<Line<'static>> {
        if content.trim().is_empty() {
            return Vec::new();
        }
        self.renderer.render(content, self.theme, width).lines
    }

    /// Builds one [`RenderGroup`] per transcript item (plus blank separator
    /// rows between items), already wrapped to `width`.
    fn build_groups(&self, width: u16) -> Vec<RenderGroup<'_>> {
        let mut groups: Vec<RenderGroup<'_>> = Vec::new();
        for (index, item) in self.state.items().iter().enumerate() {
            if index > 0 {
                groups.push(RenderGroup {
                    item: None,
                    lines: vec![Line::from("")],
                });
            }
            let item_lines = self.item_lines(item, width);
            if !item_lines.is_empty() {
                groups.push(RenderGroup {
                    item: Some(item),
                    lines: item_lines,
                });
            }
        }
        groups
    }

    /// Total rendered height of the transcript in lines, used to clamp the
    /// scroll offset. Borrows `self` only long enough to compute the sum.
    fn content_height(&self, width: u16) -> u16 {
        self.build_groups(width)
            .iter()
            .map(|group| group.lines.len() as u16)
            .sum()
    }

    /// Renders one group of lines into the buffer inside `rect`. User-message
    /// groups are drawn inside a dark card with a magenta left border;
    /// everything else is drawn with a 1-column left margin so nothing
    /// touches column 0. `rect.view_bottom` is the exclusive bottom edge of
    /// the viewport so card padding never writes past it. `start` is the
    /// index of the first visible line within the group — when it is greater
    /// than zero the viewport was scrolled past the group's leading lines.
    /// `lines` is already sliced at `start` by the caller.
    fn render_group(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        is_user: bool,
        start: u16,
    ) {
        if is_user {
            self.render_user_card(buf, lines, rect, start);
        } else {
            draw_lines(buf, rect.x.saturating_add(1), rect.y, rect.right, lines);
        }
    }

    /// Renders a user-message card: dark surface background, a single magenta
    /// left border on every row, 1 row of top padding and 1 row of bottom
    /// padding inside the card (the leading/trailing blank lines of `lines`),
    /// and the text starting two columns from the left bar. `view_bottom`
    /// clamps rendering so nothing is drawn past the bottom edge of the
    /// viewport. `start` is the index of `lines[0]` within the group: when it
    /// is zero the first line is the top padding blank and text begins one
    /// row below; when it is greater than zero the viewport was scrolled past
    /// the padding, so `lines[0]` is content and text begins on the first
    /// rendered row. The first visible line is never assumed to be padding,
    /// which avoids misaligned indices and out-of-bounds reads when the card
    /// is partially scrolled into view.
    fn render_user_card(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        start: u16,
    ) {
        let bottom = rect
            .y
            .saturating_add(lines.len() as u16)
            .min(rect.view_bottom);
        // Every card row sits on the dark surface with the magenta left bar,
        // including rows that hold no text.
        for row in rect.y..bottom {
            for col in rect.x..rect.right {
                let cell = &mut buf[(col, row)];
                cell.set_symbol(" ");
                cell.set_style(Style::default().bg(USER_CARD_BG));
            }
            let border = &mut buf[(rect.x, row)];
            border.set_symbol("│");
            border.set_style(
                Style::default()
                    .fg(USER_CARD_BORDER)
                    .bg(USER_CARD_BG)
                    .add_modifier(Modifier::BOLD),
            );
        }
        // `lines` is already sliced at `start` by the caller (`render`), so
        // `lines[0]` is the first visible line. When nothing was scrolled past
        // (`start == 0`) that first line is the top padding blank and text
        // begins one row below; when the card was scrolled into
        // (`start > 0`) the first visible line is content and text begins on
        // the first rendered row.
        let text_start = if start == 0 {
            rect.y.saturating_add(1)
        } else {
            rect.y
        };
        let text_rows = bottom.saturating_sub(text_start) as usize;
        let first = if start == 0 { 1 } else { 0 };
        let text_lines = &lines[first..lines.len().min(first + text_rows)];
        // 2-col indent: bar at rect.x, text at rect.x + 2.
        draw_lines(buf, rect.x.saturating_add(2), text_start, rect.right, text_lines);
    }
}

/// Bounding box for rendering one transcript group inside the viewport.
struct GroupRect {
    /// Left column of the rendering area.
    x: u16,
    /// Top row of the rendering area.
    y: u16,
    /// Exclusive right column.
    right: u16,
    /// Exclusive bottom row of the viewport.
    view_bottom: u16,
}

impl<'a> Widget for TranscriptWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // The transcript floats cleanly without an enclosing block: groups
        // render straight onto `area`. Assistant lines keep a 1-column left
        // margin so nothing touches column 0; user cards draw their own bar.
        //
        // Clamp the scroll offset to the total content height first, while
        // the borrow on `self` is still temporary.
        let total = self.content_height(area.width);
        let max_scroll = total.saturating_sub(area.height);
        let offset = if self.state.auto_scroll {
            max_scroll
        } else {
            self.state.scroll_offset.min(max_scroll)
        };
        self.state.scroll_offset = offset;
        self.state.content_height.store(total, Ordering::Relaxed);
        self.state.viewport_height.store(area.height, Ordering::Relaxed);
        self.state.viewport_width.store(area.width, Ordering::Relaxed);
        self.state.viewport_x.store(area.x, Ordering::Relaxed);
        self.state.viewport_y.store(area.y, Ordering::Relaxed);

        // Render every group that intersects the visible window. Blank
        // separator groups (item == None) draw nothing but still consume
        // rows, which the line-index arithmetic below accounts for.
        let groups = self.build_groups(area.width);
        let mut line_index: u16 = 0;
        for group in &groups {
            let group_height = group.lines.len() as u16;
            let group_end = line_index.saturating_add(group_height);
            if group_end <= offset {
                // Entirely above the viewport.
                line_index = group_end;
                continue;
            }
            if line_index >= offset.saturating_add(area.height) {
                // Entirely below the viewport.
                break;
            }
            let start = offset.saturating_sub(line_index);
            let end = offset
                .saturating_add(area.height)
                .saturating_sub(line_index)
                .min(group_height);
            let visible = &group.lines[start as usize..end as usize];
            let render_y = area
                .y
                .saturating_add(line_index)
                .saturating_add(start)
                .saturating_sub(offset);
            let is_user = matches!(
                group.item,
                Some(TranscriptItem::User(_) | TranscriptItem::QueuedUser { .. })
            );
            let rect = GroupRect {
                x: area.x,
                y: render_y,
                right: area.x.saturating_add(area.width),
                view_bottom: area.y.saturating_add(area.height),
            };
            self.render_group(buf, visible, rect, is_user, start);
            line_index = group_end;
        }
    }
}

/// Word-wraps a single plain-text line to at most `max_width` characters per row.
fn wrap_plain_line(line: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 {
        return vec![line.to_string()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for word in line.split_whitespace() {
        let word_len = word.chars().count();
        if current_len == 0 {
            if word_len <= max_width {
                current.push_str(word);
                current_len = word_len;
            } else {
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_width) {
                    rows.push(chunk.iter().collect());
                }
            }
        } else if current_len + 1 + word_len <= max_width {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + word_len;
        } else {
            rows.push(std::mem::take(&mut current));
            current_len = 0;
            if word_len <= max_width {
                current.push_str(word);
                current_len = word_len;
            } else {
                let chars: Vec<char> = word.chars().collect();
                for chunk in chars.chunks(max_width) {
                    rows.push(chunk.iter().collect());
                }
            }
        }
    }
    if !current.is_empty() || rows.is_empty() {
        rows.push(current);
    }
    rows
}

/// Writes `lines` into `buf` starting at column `x` on row `y`, never writing
/// past `max_x`. Each line advances to the next row, accounting for the
/// display width of multi-column Unicode glyphs (such as `✅`).
fn draw_lines(buf: &mut Buffer, x: u16, mut y: u16, max_x: u16, lines: &[Line<'static>]) {
    for line in lines {
        let mut cx = x;
        'spans: for span in &line.spans {
            for ch in span.content.chars() {
                let s = ch.to_string();
                let w = Span::raw(s.as_str()).width().max(1) as u16;
                if cx.saturating_add(w) > max_x {
                    break 'spans;
                }
                let cell = &mut buf[(cx, y)];
                cell.set_symbol(&s);
                cell.set_style(cell.style().patch(span.style));
                for extra in 1..w {
                    let trailing = &mut buf[(cx + extra, y)];
                    trailing.set_symbol("");
                    trailing.set_style(trailing.style().patch(span.style));
                }
                cx = cx.saturating_add(w);
            }
        }
        y = y.saturating_add(1);
    }
}


