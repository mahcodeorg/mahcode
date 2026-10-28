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
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Padding, Paragraph, Widget};

use crate::layout::modal_rect;
use crate::theme::TuiTheme;
use mahcode_core::SessionId;

/// Kinds of modal popups the TUI can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TuiModal {
    /// Keybindings cheatsheet and slash commands.
    Help,
    /// Searchable list of models and providers.
    ModelPicker,
    /// Searchable sessions list with project tags and selection.
    Sessions,
    /// Overseer recipe toggles (watcher, onstop, compact).
    Overseer,
    /// Interactive single/multi-choice selection with write-in buffer.
    Question(QuestionState),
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
}

/// State for [`TuiModal::Question`]: a title and prompt, selectable options,
/// optional multi-select, and a write-in buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionState {
    /// Modal title shown in the header block.
    pub title: String,
    /// Prompt shown above the options.
    pub prompt: String,
    /// Selectable options.
    pub options: Vec<String>,
    /// Whether more than one option may be selected.
    pub multi: bool,
    /// Indices of selected options.
    pub selected: Vec<usize>,
    /// Write-in buffer holding the free-form answer.
    pub buffer: String,
    /// Cursor position as a byte index into `buffer`.
    pub cursor: usize,
}

impl QuestionState {
    /// Creates a single-choice question with the given title, prompt, and
    /// options.
    pub fn single(
        title: impl Into<String>,
        prompt: impl Into<String>,
        options: Vec<String>,
    ) -> Self {
        Self {
            title: title.into(),
            prompt: prompt.into(),
            options,
            ..Default::default()
        }
    }

    /// Inserts `c` at the end of the write-in buffer.
    pub fn insert_char(&mut self, c: char) {
        self.buffer.push(c);
    }

    /// Removes the last char of the write-in buffer, if any.
    pub fn backspace(&mut self) -> Option<char> {
        let c = self.buffer.chars().next_back()?;
        let len = c.len_utf8();
        self.buffer.truncate(self.buffer.len() - len);
        Some(c)
    }

    /// Returns `true` if the option at `index` is selected.
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }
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
}

impl<'a> ModalWidget<'a> {
    /// The rectangle the modal occupies inside `area`. List modals (model
    /// picker, sessions) are 75% x 70% of the terminal clamped to 76–86
    /// columns by 20–26 rows; other modals keep the previous 80%/65%
    /// sizing.
    fn popup_rect(&self, area: Rect) -> Rect {
        match self.modal {
            TuiModal::ModelPicker | TuiModal::Sessions => modal_rect(area, 75, 70, 76, 86, 20, 26),
            _ => modal_rect(area, 80, 65, 40, area.width, 10, area.height),
        }
    }

    /// Title shown in the modal's header block (non-list modals only).
    fn title(&self) -> String {
        match self.modal {
            TuiModal::Help => "Help".to_string(),
            TuiModal::Overseer => "Overseer Recipes".to_string(),
            TuiModal::Question(q) if !q.title.is_empty() => q.title.clone(),
            TuiModal::Question(_) => "Question".to_string(),
            _ => String::new(),
        }
    }
}

impl<'a> Widget for ModalWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let popup = self.popup_rect(area);

        // Clear backdrop: blank out the area underneath the floating block.
        Clear.render(popup, buf);

        let mut block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Rgb(96, 96, 112)))
            .padding(Padding::new(2, 2, 1, 1));
        // List-based modals draw their own header line (title left, `esc`
        // right); the remaining variants use the block title.
        if !matches!(self.modal, TuiModal::ModelPicker | TuiModal::Sessions) {
            block = block.title(self.title()).title_alignment(Alignment::Center);
        }
        let inner = block.inner(popup);
        block.render(popup, buf);

        match self.modal {
            TuiModal::Help => render_help(inner, buf, self.theme),
            TuiModal::ModelPicker => render_list_modal(
                inner,
                buf,
                self.theme,
                ListModalContent {
                    sections: &filter_sections(
                        &model_picker_sections(self.available_models),
                        self.filter,
                    ),
                    filter: self.filter,
                    selected: self.selected,
                    header_title: "Select model",
                    bottom_hint: "Connect an integration ctrl+a    Favorite ctrl+f",
                },
            ),
            TuiModal::Sessions => {
                let rows = sessions_modal_rows(self.available_sessions, self.filter);
                let section = ModalSection {
                    heading: String::new(),
                    rows,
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
                        bottom_hint: "Connect an integration ctrl+a    Favorite ctrl+f",
                    },
                );
            }
            TuiModal::Overseer => render_overseer(inner, buf, self.theme),
            TuiModal::Question(q) => render_question(inner, buf, self.theme, q),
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
            "Slash commands: /help /models /sessions /overseer",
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
struct ListModalContent<'a> {
    /// Pre-filtered sections to render.
    sections: &'a [ModalSection],
    /// Filter text shown in the search row.
    filter: &'a str,
    /// Index of the selected row, over all selectable rows in display order.
    selected: usize,
    /// Header title shown bold on the left.
    header_title: &'a str,
    /// Bottom action bar hint pinned to the last inner row.
    bottom_hint: &'a str,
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
fn render_list_modal(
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

    // 2. Focused search row: `Search <filter>█` with a steady cyan block
    //    caret immediately after the filter text.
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
    if caret_x < max_x {
        let cell = &mut buf[(caret_x, search_y)];
        cell.set_symbol("█");
        cell.set_style(Style::default().fg(theme.accent));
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

/// Configured models offered by the model picker, grouped by provider.
pub fn model_picker_sections(models: &[ModelSummary]) -> Vec<ModalSection> {
    let mut sections = Vec::<ModalSection>::new();
    for model in models {
        let section = sections
            .iter_mut()
            .find(|section| section.heading == model.provider);
        let row = ModalRow::new(&model.name, &model.id).with_id(&model.id);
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
fn sessions_modal_rows(available_sessions: &[SessionSummary], filter: &str) -> Vec<ModalRow> {
    let mut rows: Vec<ModalRow> = Vec::new();
    // The sentinel is always the top row when the filter is empty or refers
    // to "new"/"session"; otherwise it is hidden so filtering can narrow to
    // real sessions only.
    let needle = filter.to_lowercase();
    let show_sentinel = filter.is_empty() || needle.contains("new") || needle.contains("session");
    if show_sentinel {
        rows.push(ModalRow::new(NEW_SESSION_LABEL, NEW_SESSION_DETAIL));
    }
    for item in filter_session_summaries(available_sessions, filter) {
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
pub fn sessions_rows(available_sessions: &[SessionSummary], filter: &str) -> Vec<SessionSummary> {
    filter_session_summaries(available_sessions, filter)
}

/// Returns `sections` filtered to rows whose label or detail contains
/// `filter` as a case-insensitive substring. Sections with no matching rows
/// are dropped. An empty filter returns every section unchanged.
fn filter_sections(sections: &[ModalSection], filter: &str) -> Vec<ModalSection> {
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
/// substring), preserving order.
fn filter_session_summaries(items: &[SessionSummary], filter: &str) -> Vec<SessionSummary> {
    let needle = filter.to_lowercase();
    items
        .iter()
        .filter(|item| {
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
) -> Vec<ModalRow> {
    match modal {
        TuiModal::ModelPicker => filter_sections(&model_picker_sections(available_models), filter)
            .into_iter()
            .flat_map(|section| section.rows)
            .collect(),
        TuiModal::Sessions => sessions_modal_rows(available_sessions, filter),
        TuiModal::Help | TuiModal::Overseer | TuiModal::Question(_) => Vec::new(),
    }
}

/// Returns the number of rows a list-based modal shows for `filter`, or
/// `0` for non-list modals such as [`TuiModal::Help`].
pub fn modal_row_count(
    modal: &TuiModal,
    filter: &str,
    available_sessions: &[SessionSummary],
    available_models: &[ModelSummary],
) -> usize {
    modal_rows(modal, filter, available_sessions, available_models).len()
}

/// Render overseer recipe toggle checkboxes.
fn render_overseer(inner: Rect, buf: &mut Buffer, theme: &TuiTheme) {
    let recipes = [("watcher", true), ("onstop", false), ("compact", true)];
    let lines: Vec<Line> = recipes
        .iter()
        .map(|(recipe, enabled)| {
            let toggle = if *enabled { "[x]" } else { "[ ]" };
            Line::from(vec![
                Span::styled(toggle, Style::default().fg(theme.success)),
                Span::styled(
                    format!("  {recipe}"),
                    Style::default().fg(theme.text_primary),
                ),
            ])
        })
        .collect();
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

/// Render a question: prompt, selectable options, and the write-in buffer.
fn render_question(inner: Rect, buf: &mut Buffer, theme: &TuiTheme, question: &QuestionState) {
    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(
            question.prompt.as_str(),
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    for (index, option) in question.options.iter().enumerate() {
        let marker = if question.is_selected(index) {
            "[x]"
        } else {
            "[ ]"
        };
        lines.push(Line::from(vec![
            Span::styled(
                marker,
                Style::default().fg(if question.is_selected(index) {
                    theme.accent
                } else {
                    theme.text_muted
                }),
            ),
            Span::styled(
                format!("  {option}"),
                Style::default().fg(theme.text_primary),
            ),
        ]));
    }
    if question.options.is_empty() {
        lines.push(Line::from(Span::styled(
            "(no options)",
            Style::default().fg(theme.text_muted),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("> ", Style::default().fg(theme.border_active)),
        Span::styled(
            question.buffer.as_str(),
            Style::default().fg(theme.text_primary),
        ),
    ]));
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
