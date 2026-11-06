//! Auto-scrolling chat viewport for user/assistant messages, thoughts and
//! tools. [`TranscriptState`] tracks scroll and auto-scroll.
//!
//! User messages use a dark card with a magenta rail and aligned text. Active
//! turns show a yellow thought header; completed turns show agent, model, and
//! duration.

use ratatui::buffer::{Buffer, CellWidth};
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

#[path = "transcript_click.rs"]
mod transcript_click;
use transcript_click::wrap_plain_line;
#[path = "transcript_selection.rs"]
mod transcript_selection;
use transcript_selection::{Point, SharedSelection};
#[path = "transcript_draw.rs"]
mod transcript_draw;
use transcript_draw::draw_lines;

#[cfg(test)]
#[path = "transcript_insert_tests.rs"]
mod transcript_insert_tests;
#[cfg(test)]
#[path = "transcript_tests.rs"]
mod transcript_tests;

#[cfg(test)]
#[path = "transcript_click_tests.rs"]
mod transcript_click_tests;

#[cfg(test)]
#[path = "transcript_control_tests.rs"]
mod transcript_control_tests;

/// One item in the transcript.
#[derive(Clone, Debug)]
pub enum TranscriptItem {
    /// A user message.
    User(String),
    /// A user message queued while a turn is running: rendered immediately
    /// with a `[Queued]` badge alongside the text, and editable or
    /// cancellable before it is dispatched.
    QueuedUser { text: String, id: usize },
    /// A message sent with Ctrl+Enter while the assistant is running.
    SteeringUser {
        text: String,
        id: mahcode_core::MessageId,
        accepted: bool,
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
    /// A system message or hint (for example an unknown slash command
    /// suggestion).
    System(String),
    /// A watchdog evaluation card, with an optional thinking trace and
    /// optional follow-up or steer message sent to the session.
    Watchdog {
        thinking: Option<ThinkingState>,
        message: Option<String>,
        kind: Option<String>,
        duration: Option<Duration>,
    },
}

/// Outcome of a mouse left-click inside the [`TranscriptWidget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TranscriptClick {
    /// Toggled the thinking block on the assistant item at `item_index`.
    ThinkingToggled(usize),
    /// Toggled the body of a tool card on an assistant item.
    ToolToggled {
        item_index: usize,
        tool_index: usize,
    },
    /// Clicked a spawned subagent card (`spawn_agent` / `subagent`).
    SubagentClicked {
        /// Persisted child session associated with this exact tool card.
        child_session_id: Option<mahcode_core::SessionId>,
        agent_name: String,
        prompt: Option<String>,
        output: Option<String>,
        is_error: bool,
        completed: bool,
    },
}

/// Maximum number of recent transcript items kept in the active render window
/// while auto-scrolling at the bottom. Older items are lazily offloaded from
/// the per-frame Markdown/Syntect pass to prevent overload on long sessions.
pub const MAX_ACTIVE_ITEMS: usize = 50;

/// Number of offloaded older items lazily paged back into the active window
/// each time the user scrolls up to the top of the current window.
pub const LAZY_LOAD_STEP: usize = 25;

/// State for the transcript viewport.
#[derive(Debug, Default)]
pub struct TranscriptState {
    /// The transcript items, oldest first.
    pub items: Vec<TranscriptItem>,
    /// Start index in `items` of the active render window (`items[window_start..]`).
    /// Items before `window_start` are lazily offloaded while at the bottom and
    /// paged back in on upward scroll.
    pub window_start: usize,
    /// Index of the selected item in `items` (set externally, e.g. by the
    /// user selecting a message). `None` falls back to the last item.
    pub selected: Option<usize>,
    /// Vertical scroll offset in rendered lines.
    pub scroll_offset: u16,
    /// Whether the viewport auto-scrolls to the bottom.
    pub auto_scroll: bool,
    /// Total rendered height of the active window in lines (updated at render time).
    pub content_height: AtomicU16,
    /// Viewport height in lines from the last render pass.
    pub viewport_height: AtomicU16,
    /// Viewport width in columns from the last render pass.
    pub viewport_width: AtomicU16,
    /// Viewport left column from the last render pass.
    pub viewport_x: AtomicU16,
    /// Viewport top row from the last render pass.
    pub viewport_y: AtomicU16,
    /// Rendered-cell snapshot and mouse selection, shared with render clones.
    selection: SharedSelection,
}

impl Clone for TranscriptState {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            window_start: self.window_start,
            selected: self.selected,
            scroll_offset: self.scroll_offset,
            auto_scroll: self.auto_scroll,
            content_height: AtomicU16::new(self.content_height.load(Ordering::Relaxed)),
            viewport_height: AtomicU16::new(self.viewport_height.load(Ordering::Relaxed)),
            viewport_width: AtomicU16::new(self.viewport_width.load(Ordering::Relaxed)),
            viewport_x: AtomicU16::new(self.viewport_x.load(Ordering::Relaxed)),
            viewport_y: AtomicU16::new(self.viewport_y.load(Ordering::Relaxed)),
            selection: self.selection.clone(),
        }
    }
}

impl TranscriptState {
    /// Creates an empty transcript state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clones transcript content and scroll state but resets runtime mouse
    /// interaction state for a cloned app/session.
    pub(crate) fn clone_without_selection(&self) -> Self {
        Self {
            items: self.items.clone(),
            window_start: self.window_start,
            selected: self.selected,
            scroll_offset: self.scroll_offset,
            auto_scroll: self.auto_scroll,
            content_height: AtomicU16::new(self.content_height.load(Ordering::Relaxed)),
            viewport_height: AtomicU16::new(self.viewport_height.load(Ordering::Relaxed)),
            viewport_width: AtomicU16::new(self.viewport_width.load(Ordering::Relaxed)),
            viewport_x: AtomicU16::new(self.viewport_x.load(Ordering::Relaxed)),
            viewport_y: AtomicU16::new(self.viewport_y.load(Ordering::Relaxed)),
            selection: SharedSelection::default(),
        }
    }

    /// Starts selecting cells in the last rendered viewport.
    pub fn begin_selection(&self, x: u16, y: u16) -> bool {
        self.selection.begin(Point { x, y })
    }

    /// Extends a mouse selection to a terminal cell.
    pub fn update_selection(&self, x: u16, y: u16) -> bool {
        self.selection.update(Point { x, y })
    }

    /// Finishes mouse selection and returns selected visible text.
    pub fn finish_selection(&self, x: u16, y: u16) -> Option<String> {
        self.selection.finish(Point { x, y })
    }

    /// Returns the text in the current selection, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.selection.selected_text()
    }

    /// Clears the current selection.
    pub fn cancel_selection(&self) {
        self.selection.cancel();
    }

    /// Whether a drag selection is currently active.
    pub fn selection_is_dragging(&self) -> bool {
        self.selection.is_dragging()
    }

    /// Lazily offloads older items outside the latest [`MAX_ACTIVE_ITEMS`]
    /// window when the viewport is pinned to the bottom (`auto_scroll`).
    pub fn rebalance_window(&mut self) {
        if self.auto_scroll {
            self.window_start = self.items.len().saturating_sub(MAX_ACTIVE_ITEMS);
        } else if self.window_start > self.items.len() {
            self.window_start = 0;
        }
    }

    /// Appends an item to the transcript. When auto-scroll is enabled (or the
    /// rendered viewport is already at the bottom of the transcript) the
    /// offset is pinned to the end on the next render and older items beyond
    /// [`MAX_ACTIVE_ITEMS`] are lazily offloaded.
    pub fn push(&mut self, item: TranscriptItem) -> usize {
        self.insert_at(self.items.len(), item)
    }

    /// Inserts an item at a transcript index, keeping queued user messages at
    /// the end so historical hydration can restore rows without reordering
    /// work that is waiting to be sent.
    pub fn insert_at(&mut self, index: usize, item: TranscriptItem) -> usize {
        let vh = self.viewport_height.load(Ordering::Relaxed);
        let max_scroll = self
            .content_height
            .load(Ordering::Relaxed)
            .saturating_sub(vh);
        if self.auto_scroll || (vh > 0 && self.scroll_offset >= max_scroll) {
            self.auto_scroll = true;
            self.scroll_offset = u16::MAX;
        }
        let insert_at = if matches!(&item, TranscriptItem::QueuedUser { .. }) {
            self.items.len()
        } else {
            index.min(self.items.len()).min(
                self.items
                    .iter()
                    .position(|existing| matches!(existing, TranscriptItem::QueuedUser { .. }))
                    .unwrap_or(self.items.len()),
            )
        };
        if let Some(selected) = self.selected
            && selected >= insert_at
        {
            self.selected = Some(selected + 1);
        }
        self.items.insert(insert_at, item);
        self.rebalance_window();
        insert_at
    }

    /// Appends or refreshes the transient provider retry notice at the end of
    /// the transcript. Retry notices are UI state and are never persisted.
    pub(crate) fn set_provider_retry_notice(&mut self, message: String) {
        if let Some(TranscriptItem::System(existing)) = self.items.last_mut()
            && existing.starts_with("⚠ Connection failed")
        {
            if *existing == message {
                return;
            }
            *existing = message;
            return;
        }
        self.clear_provider_retry_notice();
        self.push(TranscriptItem::System(message));
    }

    /// Removes transient retry notices from the transcript.
    pub(crate) fn clear_provider_retry_notice(&mut self) {
        let old_len = self.items.len();
        self.items.retain(|item| {
            !matches!(item, TranscriptItem::System(text) if text.starts_with("⚠ Connection failed"))
        });
        if self.items.len() != old_len {
            self.selected = None;
        }
        self.rebalance_window();
    }

    /// Returns the transcript items, oldest first.
    pub fn items(&self) -> &[TranscriptItem] {
        &self.items
    }

    /// Returns the active (non-offloaded) window of transcript items.
    pub fn active_items(&self) -> &[TranscriptItem] {
        let start = self.window_start.min(self.items.len());
        &self.items[start..]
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
    /// When the scroll reaches the top of the active window while earlier
    /// items are offloaded (`window_start > 0`), the previous [`LAZY_LOAD_STEP`]
    /// items are lazily paged into the active window.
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
        if base <= lines && self.window_start > 0 {
            self.window_start = self.window_start.saturating_sub(LAZY_LOAD_STEP);
        }
        self.scroll_offset = base.saturating_sub(lines);
        self.auto_scroll = false;
    }

    /// Scrolls the viewport down by `lines` lines; clamped at render time.
    ///
    /// When the scroll reaches the very bottom of the content, auto-scroll
    /// is re-enabled and older items beyond [`MAX_ACTIVE_ITEMS`] are lazily
    /// offloaded again.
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
            self.rebalance_window();
        }
    }

    /// Scrolls the viewport to the bottom and lazily offloads older items.
    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = u16::MAX;
        self.auto_scroll = true;
        self.rebalance_window();
    }

    /// Enables or disables auto-scroll to bottom.
    pub fn set_auto_scroll(&mut self, enabled: bool) {
        self.auto_scroll = enabled;
    }

    /// Removes all items, resets the scroll offset, and re-enables auto-scroll.
    pub fn clear(&mut self) {
        self.items.clear();
        self.window_start = 0;
        self.scroll_offset = 0;
        self.auto_scroll = true;
        self.content_height.store(0, Ordering::Relaxed);
        self.viewport_height.store(0, Ordering::Relaxed);
    }

    /// Replaces the item at `index` when it exists, otherwise appends it.
    pub fn replace_at(&mut self, index: usize, item: TranscriptItem) {
        if index < self.items.len() {
            let vh = self.viewport_height.load(Ordering::Relaxed);
            let max_scroll = self
                .content_height
                .load(Ordering::Relaxed)
                .saturating_sub(vh);
            if self.auto_scroll || (vh > 0 && self.scroll_offset >= max_scroll) {
                self.auto_scroll = true;
                self.scroll_offset = u16::MAX;
            }
            self.items[index] = item;
            self.rebalance_window();
        } else {
            self.push(item);
        }
    }
}

/// Magenta left border of user-message cards (`rgb(217, 70, 239)`).
const USER_CARD_BORDER: Color = Color::Rgb(217, 70, 239);
/// Shared text inset for transcript and composer content from the Chat inner
/// edge. The user card rail and composer accent both begin at that edge.
const USER_CARD_TEXT_INSET: u16 = 3;
/// Breathing room between transcript text and the Chat panel's right edge,
/// matching the composer's right-side padding.
const USER_CARD_RIGHT_PAD: u16 = 1;
/// Available wrapped columns shared by transcript and composer content.
pub(super) fn transcript_text_width(width: u16) -> u16 {
    width
        .saturating_sub(USER_CARD_TEXT_INSET + USER_CARD_RIGHT_PAD)
        .max(1)
}
/// Dark surface background of user-message cards (`#121214`).
const USER_CARD_BG: Color = Color::Rgb(18, 18, 20);
/// Cool tinted surface used to distinguish queued/steering cards.
const QUEUED_CARD_BG: Color = Color::Rgb(18, 25, 31);
/// Yellow thinking indicator (`rgb(234, 179, 8)`).
const THINKING_INDICATOR: Color = Color::Rgb(234, 179, 8);
/// Cyan watchdog indicator (`rgb(6, 182, 212)`).
const WATCHDOG_INDICATOR: Color = Color::Rgb(6, 182, 212);

/// One rendered group of lines: either one transcript item's lines or a
/// blank separator row between items.
struct RenderGroup {
    /// Whether this group represents a user card (`User` or `QueuedUser`).
    is_user: bool,
    /// Queued or steering cards use a cool background and cyan rail.
    is_queued: bool,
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
                // Reserve the rail, compact shared text inset, and right breathing room.
                let text_width = width.saturating_sub(USER_CARD_TEXT_INSET + USER_CARD_RIGHT_PAD);
                // Match the card's visible top/bottom padding to `content_height`.
                let mut lines = vec![Line::from("")];

                // If content references verified existing image files on disk,
                // render a small thumbnail preview card above the user message text.
                let images = super::image_preview::extract_existing_image_files(content);
                for img_path in images {
                    if let Some(thumb_lines) = super::image_preview::get_cached_image_thumbnail(&img_path, text_width) {
                        lines.extend(thumb_lines);
                        lines.push(Line::from(""));
                    }
                }

                lines.extend(
                    self.markdown_lines(content, text_width)
                        .into_iter()
                        .map(|line| {
                            Line::from(
                                line.spans
                                    .into_iter()
                                    .map(|mut span| {
                                        // Keep the card surface while restyling user text.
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
                // Reserve the rail, compact shared text inset, and right breathing room.
                let text_width = width.saturating_sub(USER_CARD_TEXT_INSET + USER_CARD_RIGHT_PAD);
                let mut lines = vec![Line::from("")];
                let images = super::image_preview::extract_existing_image_files(text);
                for img_path in images {
                    if let Some(thumb_lines) = super::image_preview::get_cached_image_thumbnail(&img_path, text_width) {
                        lines.extend(thumb_lines);
                        lines.push(Line::from(""));
                    }
                }
                lines.extend(
                    self.markdown_lines_with_prefix(
                        text,
                        text_width,
                        "[Queued] ",
                        Style::default()
                            .fg(self.theme.warning)
                            .add_modifier(Modifier::BOLD),
                    ),
                );
                lines.push(Line::from(""));
                lines
            }
            TranscriptItem::SteeringUser { text, accepted, .. } => {
                if text.trim().is_empty() {
                    return Vec::new();
                }
                let text_width = width.saturating_sub(USER_CARD_TEXT_INSET + USER_CARD_RIGHT_PAD);
                let mut lines = vec![Line::from("")];
                let label = if *accepted {
                    "[Steering] "
                } else {
                    "[Steering…] "
                };
                lines.extend(
                    self.markdown_lines_with_prefix(
                        text,
                        text_width,
                        label,
                        Style::default()
                            .fg(self.theme.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                );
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
                // Keep Markdown and tool output aligned with user-card and
                // composer text, with the same right-side breathing room.
                let inner_w = transcript_text_width(width);

                // Render the thinking header and optional expanded body whenever
                // a thinking trace exists (both while active and after completion,
                // matching OpenCode's persistent ReasoningPart / ThoughtEntry).
                if let Some(thinking) = thinking
                    .as_ref()
                    .filter(|t| t.is_active || !t.thinking.trim().is_empty())
                {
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
            TranscriptItem::System(hint) => {
                let inner_w = transcript_text_width(width);
                let base = Style::default()
                    .fg(if hint.starts_with("Error:") {
                        self.theme.danger
                    } else if hint.starts_with("⚠ Connection failed") {
                        self.theme.warning
                    } else {
                        self.theme.text_muted
                    })
                    .add_modifier(if hint.starts_with("⚠ Connection failed") {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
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
                                    span.style = span.style.add_modifier(base.add_modifier);
                                    span
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect()
            }
            TranscriptItem::Watchdog {
                thinking,
                message,
                kind,
                duration: _,
            } => {
                let mut lines = Vec::new();
                let inner_w = transcript_text_width(width);

                if let Some(thinking) = thinking
                    .as_ref()
                    .filter(|t| t.is_active || !t.thinking.trim().is_empty())
                {
                    let elapsed = thinking.opencode_duration_text();
                    let prefix = if thinking.is_active {
                        "*"
                    } else if thinking.transcript_expanded {
                        "-"
                    } else {
                        "+"
                    };
                    let status_text = if thinking.is_active {
                        format!("{prefix} Watchdog analyzing... · {elapsed}")
                    } else {
                        format!("{prefix} Watchdog · {elapsed}")
                    };
                    let mut header_spans = vec![Span::styled(
                        status_text.clone(),
                        Style::default()
                            .fg(WATCHDOG_INDICATOR)
                            .add_modifier(Modifier::BOLD),
                    )];
                    if !thinking.transcript_expanded {
                        if let Some(preview_span) = self.thinking_preview_span(
                            &thinking.thinking,
                            status_text.chars().count(),
                            inner_w,
                        ) {
                            header_spans.push(preview_span);
                        }
                    }
                    lines.push(Line::from(header_spans));
                    if thinking.transcript_expanded && !thinking.thinking.trim().is_empty() {
                        lines.push(Line::from(""));
                        let border_style = Style::default().fg(Color::Rgb(22, 78, 99));
                        let thought_text_style = Style::default().fg(Color::Rgb(165, 243, 252));
                        for raw_line in thinking.thinking.trim().split('\n') {
                            if raw_line.trim().is_empty() {
                                lines.push(Line::from(vec![Span::styled(
                                    " │  ".to_string(),
                                    border_style,
                                )]));
                            } else {
                                lines.push(Line::from(vec![
                                    Span::styled(" │  ".to_string(), border_style),
                                    Span::styled(raw_line.to_string(), thought_text_style),
                                ]));
                            }
                        }
                    }
                }

                if let Some(msg) = message.as_ref().filter(|m| !m.trim().is_empty()) {
                    if !lines.is_empty() {
                        lines.push(Line::from(""));
                    }
                    let badge = format!(
                        "Watchdog ({})",
                        kind.as_deref().unwrap_or("follow-up")
                    );
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!("┃ {badge}"),
                            Style::default()
                                .fg(WATCHDOG_INDICATOR)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                    let text_lines = self.markdown_lines(msg, inner_w.saturating_sub(2).max(1));
                    for mut line in text_lines {
                        line.spans.insert(
                            0,
                            Span::styled(
                                "┃ ".to_string(),
                                Style::default().fg(WATCHDOG_INDICATOR),
                            ),
                        );
                        lines.push(line);
                    }
                }
                lines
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

    /// The turn footer: `<Agent> · <Model> · {duration}s`.
    fn turn_footer(&self, duration: Duration) -> Line<'static> {
        let secs = duration.as_secs_f64();
        let muted = Style::default().fg(self.theme.text_muted);
        let mut spans = vec![Span::styled(
            self.agent_label.to_string(),
            Style::default()
                .fg(USER_CARD_BORDER)
                .add_modifier(Modifier::BOLD),
        )];
        if !self.model_label.is_empty() {
            spans.push(Span::styled(" · ".to_string(), muted));
            spans.push(Span::styled(
                self.model_label.to_string(),
                Style::default().fg(self.theme.text_primary),
            ));
        }
        spans.push(Span::styled(" · ".to_string(), muted));
        spans.push(Span::styled(format!("{secs:.1}s"), muted));
        Line::from(spans)
    }

    /// Renders Markdown content into lines at `width` columns.
    pub(crate) fn markdown_lines(&self, content: &str, width: u16) -> Vec<Line<'static>> {
        if content.trim().is_empty() {
            return Vec::new();
        }
        self.renderer.render(content, self.theme, width).lines
    }

    fn markdown_lines_with_prefix(
        &self,
        content: &str,
        width: u16,
        prefix: &str,
        style: Style,
    ) -> Vec<Line<'static>> {
        let prefix_width = prefix.cell_width();
        let body_width = width.saturating_sub(prefix_width).max(1);
        let mut lines = self.markdown_lines(content, body_width);
        if let Some(first) = lines.first_mut() {
            first
                .spans
                .insert(0, Span::styled(prefix.to_string(), style));
        }
        lines
    }

    /// Builds one [`RenderGroup`] per active transcript item (plus blank
    /// separator rows between items), already wrapped to `width`. Older items
    /// before `state.window_start` are offloaded from rendering and summarized
    /// by a dim top banner.
    fn build_groups(&self, width: u16) -> Vec<RenderGroup> {
        let mut groups: Vec<RenderGroup> = Vec::new();
        let win_start = self.state.window_start.min(self.state.items.len());
        if win_start > 0 {
            groups.push(RenderGroup {
                is_user: false,
                is_queued: false,
                lines: vec![Line::from(Span::styled(
                    format!("↑ {win_start} earlier messages offloaded — scroll up to load more"),
                    Style::default()
                        .fg(self.theme.text_muted)
                        .add_modifier(Modifier::DIM),
                ))],
            });
        }
        for (index, item) in self.state.active_items().iter().enumerate() {
            if index > 0 || win_start > 0 {
                groups.push(RenderGroup {
                    is_user: false,
                    is_queued: false,
                    lines: vec![Line::from("")],
                });
            }
            let item_lines = self.item_lines(item, width);
            if !item_lines.is_empty() {
                let is_user = matches!(
                    item,
                    TranscriptItem::User(_)
                        | TranscriptItem::QueuedUser { .. }
                        | TranscriptItem::SteeringUser { .. }
                );
                let is_queued = matches!(
                    item,
                    TranscriptItem::QueuedUser { .. } | TranscriptItem::SteeringUser { .. }
                );
                groups.push(RenderGroup {
                    is_user,
                    is_queued,
                    lines: item_lines,
                });
            }
        }
        groups
    }

    /// Total rendered height of the active transcript window in lines.
    pub(crate) fn content_height(&self, width: u16) -> u16 {
        self.build_groups(width)
            .iter()
            .map(|group| group.lines.len() as u16)
            .sum()
    }

    /// Renders one group of lines into the buffer inside `rect`. User-message
    /// groups are drawn inside a dark card with a magenta left border;
    /// everything else starts at the shared transcript text inset. `start` is
    /// the index of the first visible line after viewport scrolling.
    fn render_group(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        is_user: bool,
        is_queued: bool,
        start: u16,
    ) {
        if is_user {
            self.render_user_card(buf, lines, rect, is_queued, start);
        } else {
            draw_lines(
                buf,
                rect.x.saturating_add(USER_CARD_TEXT_INSET),
                rect.y,
                rect.right.saturating_sub(USER_CARD_RIGHT_PAD),
                lines,
            );
        }
    }

    /// Renders a padded user card with a magenta rail and shared text inset.
    /// `start` is the index of the first visible line after scrolling; the
    /// leading blank line is skipped when the card's padding was scrolled past.
    fn render_user_card(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        is_queued: bool,
        start: u16,
    ) {
        let background = if is_queued {
            QUEUED_CARD_BG
        } else {
            USER_CARD_BG
        };
        let rail = if is_queued {
            self.theme.accent
        } else {
            USER_CARD_BORDER
        };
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
                cell.set_style(Style::default().bg(background));
            }
            let border = &mut buf[(rect.x, row)];
            border.set_symbol("│");
            border.set_style(
                Style::default()
                    .fg(rail)
                    .bg(background)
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
        // Keep message text on the compact shared inset used by the composer.
        draw_lines(
            buf,
            rect.x.saturating_add(USER_CARD_TEXT_INSET),
            text_start,
            rect.right.saturating_sub(USER_CARD_RIGHT_PAD),
            text_lines,
        );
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
        // Build the active window groups once per render pass and derive total
        // height directly from `groups` (avoiding a duplicate Markdown/Syntect pass).
        let groups = self.build_groups(area.width);
        let total: u16 = groups.iter().map(|group| group.lines.len() as u16).sum();
        let max_scroll = total.saturating_sub(area.height);
        let offset = if self.state.auto_scroll {
            max_scroll
        } else {
            self.state.scroll_offset.min(max_scroll)
        };
        self.state.scroll_offset = offset;
        self.state.content_height.store(total, Ordering::Relaxed);
        self.state
            .viewport_height
            .store(area.height, Ordering::Relaxed);
        self.state
            .viewport_width
            .store(area.width, Ordering::Relaxed);
        self.state.viewport_x.store(area.x, Ordering::Relaxed);
        self.state.viewport_y.store(area.y, Ordering::Relaxed);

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
            let rect = GroupRect {
                x: area.x,
                y: render_y,
                right: area.x.saturating_add(area.width),
                view_bottom: area.y.saturating_add(area.height),
            };
            self.render_group(buf, visible, rect, group.is_user, group.is_queued, start);
            line_index = group_end;
        }
        self.state.selection.capture(area, buf);
    }
}
