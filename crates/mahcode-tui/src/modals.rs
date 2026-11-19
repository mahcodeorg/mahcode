//! Command modals: centered floating popups rendered over the main UI.
//!
//! [`TuiModal`] enumerates the popups the TUI can show. [`ModalWidget`]
//! renders the active modal over a centered floating block with a [`Clear`]
//! backdrop, so the underlying UI shows through blank space around it.
//!
//! [`TuiModal::ModelPicker`] and [`TuiModal::Sessions`] use an OpenCode-style
//! focused-search layout: a header with the modal title on the left and an
//! `esc` hint on the right, a dedicated `Search <filter>█` row with a live
//! cyan block caret, categorized rows with an inverted cyan selection bar,
//! and a bottom action bar pinned to the last inner row.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Widget};

use crate::layout::modal_rect;
#[path = "permission_modal.rs"]
mod permission_modal;
#[path = "question_modal.rs"]
mod question_modal;
use crate::handoff_modal::{HandoffModalState, handoff_rows, render_handoff};
use crate::theme::TuiTheme;
use mahcode_core::SessionId;
pub use permission_modal::PermissionPromptState;
pub use question_modal::{QuestionMode, QuestionOption, QuestionState};

/// Kinds of modal popups the TUI can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TuiModal {
    /// Keybindings cheatsheet and slash commands.
    Help,
    /// Searchable list of models and providers.
    ModelPicker,
    /// Handoff confirmation dialog with native model selection.
    Handoff(HandoffModalState),
    /// Searchable sessions list with project tags and selection.
    Sessions,
    /// Menu to connect local/cloud provider integrations.
    ConnectIntegration,
    /// Interactive single/multi-choice selection with write-in buffer.
    Question(QuestionState),
    /// Permission decision for an out-of-workspace tool request.
    Permission(PermissionPromptState),
}

/// A single selectable row inside a list-based modal.
///
/// `label` is the primary (bold) text. `detail` is the muted secondary text
/// shown on the same line, e.g. a provider tag or project directory.
/// `badge` is an optional right-aligned status badge, e.g. `[active]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModalRow {
    /// Stable identifier used when this row represents a configured model.
    pub id: Option<String>,
    /// Primary display text.
    pub label: String,
    /// Muted secondary text shown on the same row.
    pub detail: String,
    /// Optional right-aligned status badge.
    pub badge: String,
}

impl ModalRow {
    /// Creates a row with `label` and `detail` and no badge.
    pub fn new(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            detail: detail.into(),
            badge: String::new(),
        }
    }

    /// Attaches a stable selection identifier to a model row.
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Attaches a right-aligned status badge to the row.
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = badge.into();
        self
    }
}

/// A categorized section inside a list-based modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModalSection {
    /// Section heading shown in bold accent (`theme.accent`). Empty headings
    /// are not rendered, which keeps uncategorized lists (such as sessions)
    /// clean.
    pub heading: String,
    /// Rows in this section.
    pub rows: Vec<ModalRow>,
}

/// A lightweight summary of a session shown in the sessions modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSummary {
    /// Session id, used to (re)subscribe the WebSocket when the session is
    /// selected.
    pub id: SessionId,
    /// Session title shown as the row label.
    pub title: String,
    /// Project directory shown as the muted detail tag.
    pub project: String,
    /// Session status shown as the right-aligned badge.
    pub status: String,
}

/// A model supplied by the daemon's explicit configuration registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSummary {
    pub id: String,
    pub provider: String,
    pub name: String,
    /// Provider-reported context window size, when available.
    pub context_window_tokens: Option<u64>,
}

/// Renders the active modal over a centered floating block with a `Clear`
/// backdrop.
pub struct ModalWidget<'a> {
    /// The modal to render.
    pub modal: &'a TuiModal,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
    /// Filter text typed into the active list-based modal.
    pub filter: &'a str,
    /// Zero-based selected row within the modal's list.
    pub selected: usize,
    /// Live sessions offered by the sessions modal. When non-empty these are
    /// shown; otherwise the modal falls back to its built-in catalog.
    pub available_sessions: &'a [SessionSummary],
    /// Models explicitly configured in the daemon.
    pub available_models: &'a [ModelSummary],
    /// Favorited model IDs.
    pub favorite_models: &'a [String],
    /// Render tick used to blink the search caret.
    pub tick: u64,
    /// Chat column area used to align bottom-sheet modals with the chat column.
    pub chat_area: Option<Rect>,
    /// Current working directory (project path) for filtering sessions modal.
    pub cwd: &'a str,
    /// Whether to show only sessions from the current project in sessions modal.
    pub show_current_project_only: bool,
}

impl<'a> ModalWidget<'a> {
    /// The rectangle the modal occupies inside `area`. List modals (model
    /// picker, sessions) are 75% x 70% of the terminal clamped to 76–86
    /// columns by 20–26 rows; other modals keep the previous 80%/65%
    /// sizing.
    fn popup_rect(&self, area: Rect) -> Rect {
        match self.modal {
            TuiModal::ModelPicker
            | TuiModal::Handoff(_)
            | TuiModal::Sessions
            | TuiModal::ConnectIntegration => {
                modal_rect(area, 75, 70, 76, 86, 20, 26)
            }
            TuiModal::Question(question) => {
                question_modal::question_rect(self.chat_area.unwrap_or(area), question)
            }
            TuiModal::Permission(prompt) => {
                permission_modal::permission_rect(self.chat_area.unwrap_or(area), prompt)
            }
            _ => modal_rect(area, 80, 65, 40, area.width, 10, area.height),
        }
    }

    /// Title shown in the modal's header block (non-list modals only).
    fn title(&self) -> String {
        match self.modal {
            TuiModal::Help => "Help".to_string(),
            TuiModal::ConnectIntegration => "Connect an integration".to_string(),
            TuiModal::Question(q) if !q.title.is_empty() => q.title.clone(),
            TuiModal::Question(_) => "Question".to_string(),
            TuiModal::Permission(_) => "Permission request".to_string(),
            _ => String::new(),
        }
    }
}

impl<'a> Widget for ModalWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let popup = self.popup_rect(area);

        // Clear backdrop: blank out the area underneath the floating block.
        Clear.render(popup, buf);

        if let TuiModal::Question(question) = self.modal {
            question_modal::render_question(popup, buf, self.theme, question);
            return;
        }
        if let TuiModal::Permission(prompt) = self.modal {
            permission_modal::render_permission(popup, buf, self.theme, prompt);
            return;
        }

        let mut block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            // Ratatui applies `border_style` over the block style on edge
            // cells. Keep the same surface background there so the border
            // belongs to the panel instead of looking like a second floating
            // rectangle offset around a darker inner panel.
            .border_style(
                Style::default()
                    .fg(self.theme.border)
                    .bg(self.theme.surface),
            )
            .style(Style::default().bg(self.theme.surface))
            .padding(Padding::new(2, 2, 1, 1));
        // List-based modals draw their own header line (title left, `esc`
        // right); the remaining variants use the block title.
        if !matches!(
            self.modal,
            TuiModal::ModelPicker
                | TuiModal::Handoff(_)
                | TuiModal::Sessions
                | TuiModal::ConnectIntegration
        ) {
            block = block.title(self.title()).title_alignment(Alignment::Center);
        }
        let inner = block.inner(popup);
        block.render(popup, buf);

        match self.modal {
            TuiModal::Help => render_help(inner, buf, self.theme),
            TuiModal::Handoff(state) => render_handoff(
                inner,
                buf,
                self.theme,
                state,
                self.available_models,
                self.favorite_models,
                self.filter,
                self.selected,
                self.tick,
            ),
            TuiModal::ModelPicker => {
                let sections = filter_sections(
                    &model_picker_sections(self.available_models, self.favorite_models),
                    self.filter,
                );
                let rows: Vec<ModalRow> = sections.iter().flat_map(|s| s.rows.clone()).collect();
                let is_selected_fav = rows
                    .get(self.selected)
                    .and_then(|r| r.id.as_deref())
                    .map(|id| self.favorite_models.iter().any(|fav| fav == id))
                    .unwrap_or(false);
                let fav_hint = if is_selected_fav {
                    "Unfavorite ctrl+f"
                } else {
                    "Favorite ctrl+f"
                };
                let bottom_hint = format!("Connect an integration ctrl+a    {}", fav_hint);
                render_list_modal(
                    inner,
                    buf,
                    self.theme,
                    ListModalContent {
                        sections: &sections,
                        filter: self.filter,
                        selected: self.selected,
                        header_title: "Select model",
                        bottom_hint: &bottom_hint,
                        tick: self.tick,
                    },
                );
            }
            TuiModal::ConnectIntegration => {
                let sections = filter_sections(
                    &connect_integration_sections(),
                    self.filter,
                );
                render_list_modal(
                    inner,
                    buf,
                    self.theme,
                    ListModalContent {
                        sections: &sections,
                        filter: self.filter,
                        selected: self.selected,
                        header_title: "Connect an integration",
                        bottom_hint: "Connect Enter    Back esc",
                        tick: self.tick,
                    },
                );
            }
            TuiModal::Sessions => {
                let rows = sessions_modal_rows(
                    self.available_sessions,
                    self.filter,
                    self.cwd,
                    self.show_current_project_only,
                );
                let section = ModalSection {
                    heading: String::new(),
                    rows,
                };
                let project_hint = if self.show_current_project_only {
                    "All projects ctrl+a"
                } else {
                    "Current project ctrl+a"
                };
                render_list_modal(
                    inner,
                    buf,
                    self.theme,
                    ListModalContent {
                        sections: std::slice::from_ref(&section),
                        filter: self.filter,
                        selected: self.selected,
                        header_title: "Select session",
                        bottom_hint: &format!("{}    Rename ctrl+r    Delete ctrl+d", project_hint),
                        tick: self.tick,
                    },
                );
            }
            TuiModal::Question(q) => question_modal::render_question(inner, buf, self.theme, q),
            TuiModal::Permission(q) => {
                permission_modal::render_permission(inner, buf, self.theme, q)
            }
        }
    }
}

/// Render the help cheatsheet: keybindings and slash commands.
fn render_help(inner: Rect, buf: &mut Buffer, theme: &TuiTheme) {
    let lines = vec![
        Line::from(Span::styled(
            "Keybindings",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        key_line("↑/↓", "scroll transcript", theme),
        key_line("Enter", "send message", theme),
        key_line("Esc x 2", "abort current run", theme),
        key_line("?", "open this help", theme),
        key_line("Tab", "toggle side panel", theme),
        Line::from(""),
        Line::from(Span::styled(
            "Slash commands: /help /models /sessions",
            Style::default().fg(theme.text_muted),
        )),
    ];
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

/// One help line: a key hint left-aligned in a fixed column, then the action.
fn key_line<'a>(key: &'a str, action: &'a str, theme: &'a TuiTheme) -> Line<'a> {
    Line::from(vec![
        Span::styled(
            format!("{key:<12}"),
            Style::default().fg(theme.border_active),
        ),
        Span::styled(action, Style::default().fg(theme.text_primary)),
    ])
}

/// Content of a focused-search list modal.
pub(crate) struct ListModalContent<'a> {
    /// Pre-filtered sections to render.
    pub(crate) sections: &'a [ModalSection],
    /// Filter text shown in the search row.
    pub(crate) filter: &'a str,
    /// Index of the selected row, over all selectable rows in display order.
    pub(crate) selected: usize,
    /// Header title shown bold on the left.
    pub(crate) header_title: &'a str,
    /// Bottom action bar hint pinned to the last inner row.
    pub(crate) bottom_hint: &'a str,
    /// Render tick for blinking the search caret.
    pub(crate) tick: u64,
}

/// Render a categorized, focused-search list modal in the OpenCode style.
///
/// Layout inside `inner`:
/// - header line: title bold on the left, `esc` muted on the right
/// - `Search <filter>█` row with a steady cyan block caret
/// - sections with bold cyan headings and rows
/// - bottom action bar pinned to the last inner row
///
/// The selected row renders with a full-width inverted cyan background
/// (`bg: theme.accent`, `fg: theme.bg`, bold) prefixed with `● `.
pub(crate) fn render_list_modal(
    inner: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    content: ListModalContent<'_>,
) {
    let ListModalContent {
        sections,
        filter,
        selected,
        header_title,
        bottom_hint,
        tick,
    } = content;
    let max_x = inner.x.saturating_add(inner.width);
    let bottom_y = inner.y.saturating_add(inner.height.saturating_sub(1));

    // Content region: the header, search row, and a gap occupy the first
    // three inner rows; the bottom hint pins to the last inner row. `budget`
    // is the number of rows left for sections and list rows.
    let content_start_y = inner.y.saturating_add(3);
    let budget = bottom_y.saturating_sub(content_start_y);

    // Pass 1: locate the selected row's line index within the content
    // region, so we can compute a scroll offset that keeps it visible.
    let mut selected_line: Option<u16> = None;
    let mut y = content_start_y;
    let mut flat_index = 0usize;
    for section in sections {
        if !section.heading.is_empty() {
            y += 1;
        }
        for _row in &section.rows {
            if flat_index == selected {
                selected_line = Some(y);
            }
            flat_index += 1;
            y += 1;
        }
        y += 1; // gap between sections
    }

    // Pass 2: scroll so `selected` is always visible inside the row budget.
    // When the content fits, `scroll_offset` stays 0 and rendering is
    // identical to the unscrolled layout.
    let mut scroll_offset: u16 = 0;
    if let Some(line) = selected_line {
        if budget > 0 && line >= content_start_y.saturating_add(budget) {
            scroll_offset = (line - content_start_y).saturating_sub(budget.saturating_sub(1));
        }
    }

    // 1. Header: title on the left, `esc` hint on the right.
    write_text(
        buf,
        inner.x,
        inner.y,
        max_x,
        header_title,
        Style::default()
            .fg(theme.text_primary)
            .add_modifier(Modifier::BOLD),
    );
    write_right_aligned(
        buf,
        inner,
        inner.y,
        "esc",
        Style::default().fg(theme.text_muted),
    );

    // 2. Focused search row: `Search <filter>` with a blinking block caret.
    let search_y = inner.y.saturating_add(1);
    write_text(
        buf,
        inner.x,
        search_y,
        max_x,
        "Search ",
        Style::default().fg(theme.text_primary),
    );
    let search_label_x = inner.x.saturating_add(7); // len("Search ")
    write_text(
        buf,
        search_label_x,
        search_y,
        max_x,
        filter,
        Style::default().fg(theme.text_primary),
    );
    let caret_x = search_label_x.saturating_add(Span::raw(filter).width() as u16);
    if caret_x < max_x && tick % 30 < 18 {
        let cell = &mut buf[(caret_x, search_y)];
        cell.set_symbol("█");
        cell.set_style(Style::default().fg(theme.text_primary).bg(theme.accent));
    }

    // 3. Gap before the sections is implicit in content_start_y.

    // 4. Sections: bold cyan headings, then rows. `nat` is the natural
    //    screen row each content element would occupy without scrolling;
    //    `screen_y` is where it is actually drawn once `scroll_offset` is
    //    applied. Only elements whose natural row falls within
    //    [top_limit, bottom_limit) are rendered, keeping `selected` in view.
    let top_limit = content_start_y.saturating_add(scroll_offset);
    let bottom_limit = top_limit.saturating_add(budget);
    let mut nat = content_start_y;
    let mut screen_y = content_start_y;
    let mut flat_index = 0usize;
    for section in sections {
        if nat >= bottom_limit {
            break;
        }
        if screen_y >= bottom_y {
            break;
        }
        if !section.heading.is_empty() {
            if nat >= top_limit && screen_y < bottom_y {
                write_text(
                    buf,
                    inner.x,
                    screen_y,
                    max_x,
                    &section.heading,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                );
                screen_y += 1;
            }
            nat += 1;
        }
        for row in &section.rows {
            if nat >= bottom_limit {
                break;
            }
            if screen_y >= bottom_y {
                break;
            }
            if nat >= top_limit {
                render_list_row(buf, theme, inner, screen_y, row, flat_index == selected);
                screen_y += 1;
            }
            nat += 1;
            flat_index += 1;
        }
        // Gap row between sections.
        if nat >= top_limit && nat < bottom_limit && screen_y < bottom_y {
            screen_y += 1;
        }
        nat += 1;
    }

    // 5. Bottom action bar pinned to the last inner row.
    write_text(
        buf,
        inner.x,
        bottom_y,
        max_x,
        bottom_hint,
        Style::default().fg(theme.text_muted),
    );
}

/// Render one selectable row.
///
/// Selected rows get a full-width inverted cyan background with a `● `
/// prefix; non-selected rows render the label in primary text with muted
/// detail/badge. Without a badge, `detail` is right-aligned after a ` · `
/// separator. With a badge (sessions), `detail` follows the label and the
/// badge sits at the inner edge; neither overlaps the other.
fn render_list_row(
    buf: &mut Buffer,
    theme: &TuiTheme,
    inner: Rect,
    y: u16,
    row: &ModalRow,
    selected: bool,
) {
    let max_x = inner.x.saturating_add(inner.width);

    if selected {
        // Full-width inverted bar: bg accent, fg bg, bold.
        let inv = Style::default()
            .bg(theme.accent)
            .fg(theme.bg)
            .add_modifier(Modifier::BOLD);
        for cx in inner.x..max_x {
            let cell = &mut buf[(cx, y)];
            cell.set_symbol(" ");
            cell.set_style(inv);
        }
        let mut x = write_text(buf, inner.x, y, max_x, "● ", inv);
        x = write_text(buf, x, y, max_x, &row.label, inv);
        if !row.detail.is_empty() && !row.badge.is_empty() {
            // Detail sits between the label and the right-aligned badge.
            let after_label = x.saturating_add(2);
            let badge_x = max_x.saturating_sub(row.badge.len() as u16);
            if let Some(detail_x) = badge_x.checked_sub(row.detail.len() as u16) {
                if detail_x >= after_label {
                    write_text(buf, detail_x, y, max_x, &row.detail, inv);
                }
            }
        } else if !row.detail.is_empty() {
            // Right-align the detail at the inner edge.
            let detail_x = max_x.saturating_sub(row.detail.len() as u16);
            let after_label = x.saturating_add(2);
            if detail_x > after_label {
                write_text(buf, detail_x, y, max_x, &row.detail, inv);
            }
        }
        if !row.badge.is_empty() {
            let badge_x = max_x.saturating_sub(row.badge.len() as u16);
            write_text(buf, badge_x, y, max_x, &row.badge, inv);
        }
        return;
    }

    let primary = Style::default().fg(theme.text_primary);
    let muted = Style::default().fg(theme.text_muted);

    let mut x = write_text(buf, inner.x, y, max_x, "  ", primary);
    x = write_text(buf, x, y, max_x, &row.label, primary);
    if !row.badge.is_empty() {
        // Detail follows the label; the badge is right-aligned at the edge.
        if !row.detail.is_empty() {
            let after_label = x.saturating_add(2);
            let badge_x = max_x.saturating_sub(row.badge.len() as u16);
            if after_label + row.detail.len() as u16 <= badge_x {
                write_text(buf, after_label, y, max_x, &row.detail, muted);
            }
        }
        let badge_color = if row.badge == "[active]" {
            theme.success
        } else {
            theme.text_muted
        };
        let badge_x = max_x.saturating_sub(row.badge.len() as u16);
        if badge_x > x {
            write_text(
                buf,
                badge_x,
                y,
                max_x,
                &row.badge,
                Style::default().fg(badge_color),
            );
        }
    } else if !row.detail.is_empty() {
        // Right-align ` · detail` at the inner edge.
        let suffix = format!(" · {}", row.detail);
        let suffix_x = max_x.saturating_sub(suffix.len() as u16).max(inner.x);
        if suffix_x > x {
            write_text(buf, suffix_x, y, max_x, &suffix, muted);
        }
    }
}

/// Writes `text` into `buf` starting at column `x` on row `y`, never writing
/// past `max_x`. Returns the column after the last written character.
fn write_text(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, text: &str, style: Style) -> u16 {
    for ch in text.chars() {
        if x >= max_x {
            break;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(style);
        x = x.saturating_add(1);
    }
    x
}

/// Writes `text` right-aligned at the inner edge of `inner` on row `y`.
fn write_right_aligned(buf: &mut Buffer, inner: Rect, y: u16, text: &str, style: Style) {
    let max_x = inner.x.saturating_add(inner.width);
    let x = max_x.saturating_sub(text.len() as u16).max(inner.x);
    write_text(buf, x, y, max_x, text, style);
}

/// Path to the favorite models JSON file (`~/.config/mahcode/favorites.json`).
pub fn favorites_file_path() -> Option<std::path::PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(std::path::PathBuf::from)
        .or_else(std::env::home_dir)
        .map(|h| h.join(".config/mahcode/favorites.json"))
}

/// Loads favorited model IDs from `~/.config/mahcode/favorites.json`.
pub fn load_favorite_models() -> Vec<String> {
    let Some(path) = favorites_file_path() else {
        return Vec::new();
    };
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(favs) = serde_json::from_str::<Vec<String>>(&text) {
            return favs;
        }
    }
    Vec::new()
}

/// Saves favorited model IDs to `~/.config/mahcode/favorites.json`.
pub fn save_favorite_models(favorites: &[String]) {
    if cfg!(test) {
        return;
    }
    let Some(path) = favorites_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(favorites) {
        let _ = std::fs::write(&path, json);
    }
}

/// Available integrations and providers offered in the connect integration modal.
pub fn connect_integration_sections() -> Vec<ModalSection> {
    vec![
        ModalSection {
            heading: "Gateways".to_string(),
            rows: vec![
                ModalRow::new(
                    "WireLLM",
                    "Local / Remote Gateway (http://127.0.0.1:8765/v1)",
                )
                .with_id("wirellm")
                .with_badge("Recommended"),
                ModalRow::new(
                    "OpenCode Zen / Go",
                    "Free coding models (https://opencode.ai/zen/go/v1)",
                )
                .with_id("opencode-go")
                .with_badge("Free"),
            ],
        },
        ModalSection {
            heading: "Providers".to_string(),
            rows: vec![
                ModalRow::new("Anthropic", "Claude 3.7 Sonnet, Claude 3.5 Haiku")
                    .with_id("anthropic"),
                ModalRow::new("OpenAI", "GPT-4o, o3-mini").with_id("openai"),
                ModalRow::new(
                    "Google Gemini",
                    "Gemini 2.5 Flash, Gemini 2.5 Pro",
                )
                .with_id("gemini"),
                ModalRow::new("Groq", "Fast Llama & DeepSeek inference")
                    .with_id("groq"),
                ModalRow::new("OpenRouter", "Aggregated open models")
                    .with_id("openrouter"),
                ModalRow::new("Custom", "Custom OpenAI-compatible baseUrl")
                    .with_id("custom"),
            ],
        },
    ]
}

/// Configured models offered by the model picker, grouped by provider with
/// an optional top `Favorites` section.
pub fn model_picker_sections(
    models: &[ModelSummary],
    favorites: &[String],
) -> Vec<ModalSection> {
    let mut sections = Vec::<ModalSection>::new();

    // 1. Favorites section at the top
    let mut favorite_rows = Vec::new();
    for fav_id in favorites {
        if let Some(model) = models.iter().find(|m| &m.id == fav_id) {
            favorite_rows.push(
                ModalRow::new(&model.name, &model.id)
                    .with_id(&model.id)
                    .with_badge("★ Favorite"),
            );
        }
    }
    if !favorite_rows.is_empty() {
        sections.push(ModalSection {
            heading: "Favorites".to_string(),
            rows: favorite_rows,
        });
    }

    // 2. Providers sections
    for model in models {
        let is_fav = favorites.iter().any(|fav| fav == &model.id);
        let section = sections
            .iter_mut()
            .find(|section| section.heading == model.provider);
        let mut row = ModalRow::new(&model.name, &model.id).with_id(&model.id);
        if is_fav {
            row.badge = "★".to_string();
        }
        if let Some(section) = section {
            section.rows.push(row);
        } else {
            sections.push(ModalSection {
                heading: model.provider.clone(),
                rows: vec![row],
            });
        }
    }
    sections
}

/// Label of the sentinel row that always tops the sessions modal. Selecting
/// it starts a brand-new (lazily created) session rather than switching to an
/// existing one.
pub const NEW_SESSION_LABEL: &str = "+ New session";

/// Detail text shown on the `+ New session` sentinel row.
const NEW_SESSION_DETAIL: &str = "Create a new interactive session";

/// Builds the sessions-modal rows in display order: the `+ New session`
/// sentinel first (when the filter admits it), then the real sessions
/// matched by `filter`. This is the order [`modal_selected`] indexes into.
fn sessions_modal_rows(
    available_sessions: &[SessionSummary],
    filter: &str,
    cwd: &str,
    show_current_project_only: bool,
) -> Vec<ModalRow> {
    let mut rows: Vec<ModalRow> = Vec::new();
    // The sentinel is always the top row when the filter is empty or refers
    // to "new"/"session"; otherwise it is hidden so filtering can narrow to
    // real sessions only.
    let needle = filter.to_lowercase();
    let show_sentinel = filter.is_empty() || needle.contains("new") || needle.contains("session");
    if show_sentinel {
        rows.push(ModalRow::new(NEW_SESSION_LABEL, NEW_SESSION_DETAIL));
    }
    for item in filter_session_summaries(available_sessions, filter, cwd, show_current_project_only)
    {
        let is_raw_uuid = item.project.len() == 36
            && item.project.chars().filter(|c| *c == '-').count() == 4
            && item
                .project
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == '-');
        let project = if is_raw_uuid {
            ""
        } else {
            item.project.as_str()
        };
        rows.push(
            ModalRow::new(&item.title, project)
                .with_badge(format!("[{}]", item.status.to_lowercase())),
        );
    }
    rows
}

/// Session summaries for the sessions modal in display order, filtered by
/// `filter`. Real sessions only — the `+ New session` sentinel is prepended
/// by [`sessions_modal_rows`].
pub fn sessions_rows(
    available_sessions: &[SessionSummary],
    filter: &str,
    cwd: &str,
    show_current_project_only: bool,
) -> Vec<SessionSummary> {
    filter_session_summaries(available_sessions, filter, cwd, show_current_project_only)
}

/// Returns `sections` filtered to rows whose label or detail contains
/// `filter` as a case-insensitive substring. Sections with no matching rows
/// are dropped. An empty filter returns every section unchanged.
pub(crate) fn filter_sections(sections: &[ModalSection], filter: &str) -> Vec<ModalSection> {
    if filter.is_empty() {
        return sections.to_vec();
    }
    let needle = filter.to_lowercase();
    sections
        .iter()
        .filter_map(|section| {
            let rows: Vec<ModalRow> = section
                .rows
                .iter()
                .filter(|row| {
                    row.label.to_lowercase().contains(&needle)
                        || row.detail.to_lowercase().contains(&needle)
                })
                .cloned()
                .collect();
            (!rows.is_empty()).then_some(ModalSection {
                heading: section.heading.clone(),
                rows,
            })
        })
        .collect()
}

/// Filter session summaries by title or project (case-insensitive
/// substring), preserving order. Optionally filters to current project only.
fn filter_session_summaries(
    items: &[SessionSummary],
    filter: &str,
    cwd: &str,
    show_current_project_only: bool,
) -> Vec<SessionSummary> {
    let needle = filter.to_lowercase();
    items
        .iter()
        .filter(|item| {
            if show_current_project_only && !cwd.is_empty() && item.project != cwd {
                return false;
            }
            item.title.to_lowercase().contains(&needle)
                || item.project.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

/// All selectable rows of `modal` matching `filter`, in display order — the
/// order [`modal_selected`](crate::App::modal_selected) indexes into.
///
/// For [`TuiModal::Sessions`], `available_sessions` is used when non-empty,
/// otherwise the demo sessions are shown.
pub fn modal_rows(
    modal: &TuiModal,
    filter: &str,
    available_sessions: &[SessionSummary],
    available_models: &[ModelSummary],
    cwd: &str,
    show_current_project_only: bool,
    favorite_models: &[String],
) -> Vec<ModalRow> {
    match modal {
        TuiModal::ModelPicker => {
            filter_sections(&model_picker_sections(available_models, favorite_models), filter)
                .into_iter()
                .flat_map(|section| section.rows)
                .collect()
        }
        TuiModal::Handoff(state) => handoff_rows(
            available_models,
            favorite_models,
            state.selected_model.as_deref(),
            filter,
        ),
        TuiModal::ConnectIntegration => {
            filter_sections(&connect_integration_sections(), filter)
                .into_iter()
                .flat_map(|section| section.rows)
                .collect()
        }
        TuiModal::Sessions => {
            sessions_modal_rows(available_sessions, filter, cwd, show_current_project_only)
        }
        TuiModal::Help | TuiModal::Question(_) | TuiModal::Permission(_) => Vec::new(),
    }
}

/// Returns the number of rows a list-based modal shows for `filter`, or
/// `0` for non-list modals such as [`TuiModal::Help`].
pub fn modal_row_count(
    modal: &TuiModal,
    filter: &str,
    available_sessions: &[SessionSummary],
    available_models: &[ModelSummary],
    cwd: &str,
    show_current_project_only: bool,
    favorite_models: &[String],
) -> usize {
    modal_rows(
        modal,
        filter,
        available_sessions,
        available_models,
        cwd,
        show_current_project_only,
        favorite_models,
    )
    .len()
}

#[cfg(test)]
#[path = "modals_picker_tests.rs"]
mod modals_picker_tests;
#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
