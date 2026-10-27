//! Command modals: centered floating popups rendered over the main UI.
//!
//! [`TuiModal`] enumerates the popups the TUI can show. [`ModalWidget`]
//! renders the active modal over a centered floating block with a [`Clear`]
//! backdrop, so the underlying UI shows through blank space around it.

use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};

use crate::layout::modal_rect;
use crate::theme::TuiTheme;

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
    pub fn single(title: impl Into<String>, prompt: impl Into<String>, options: Vec<String>) -> Self {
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
    /// Optional filter text applied to list-based modals.
    pub filter: &'a str,
    /// Zero-based selected row within the modal's list.
    pub selected: usize,
}

impl<'a> ModalWidget<'a> {
    /// The rectangle the modal occupies inside `area`: 80% width and 65%
    /// height, clamped to sane min/max bounds.
    fn popup_rect(&self, area: Rect) -> Rect {
        modal_rect(area, 80, 65, 40, area.width, 10, area.height)
    }

    /// Title shown in the modal's header block.
    fn title(&self) -> String {
        match self.modal {
            TuiModal::Help => "Help".to_string(),
            TuiModal::ModelPicker => "Model Picker".to_string(),
            TuiModal::Sessions => "Sessions".to_string(),
            TuiModal::Overseer => "Overseer Recipes".to_string(),
            TuiModal::Question(q) if !q.title.is_empty() => q.title.clone(),
            TuiModal::Question(_) => "Question".to_string(),
        }
    }
}

impl<'a> Widget for ModalWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let popup = self.popup_rect(area);

        // Clear backdrop: blank out the area underneath the floating block.
        Clear.render(popup, buf);

        let title = self.title();
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.theme.border_active))
            .title(Line::from(Span::styled(
                title.as_str(),
                Style::default().add_modifier(Modifier::BOLD),
            )))
            .title_alignment(Alignment::Center);
        let inner = block.inner(popup);
        block.render(popup, buf);

        match self.modal {
            TuiModal::Help => render_help(inner, buf, self.theme),
            TuiModal::ModelPicker => {
                render_list(
                    inner,
                    buf,
                    self.theme,
                    &filtered_models(self.filter),
                    self.selected,
                    self.filter,
                )
            }
            TuiModal::Sessions => {
                render_list(
                    inner,
                    buf,
                    self.theme,
                    &filtered_rows(&session_rows(), self.filter),
                    self.selected,
                    self.filter,
                )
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
            Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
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
        Span::styled(format!("{key:<12}"), Style::default().fg(theme.border_active)),
        Span::styled(action, Style::default().fg(theme.text_primary)),
    ])
}

/// Render a list of rows with an optional highlight on the selected row.
fn render_list(
    inner: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    rows: &[String],
    selected: usize,
    filter: &str,
) {
    let mut lines: Vec<Line> = Vec::new();
    if !filter.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("Filter: {filter}"),
            Style::default().fg(theme.text_muted),
        )));
        lines.push(Line::from(""));
    }
    for (index, row) in rows.iter().enumerate() {
        let selected_style = Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD);
        let style = if index == selected {
            selected_style
        } else {
            Style::default().fg(theme.text_primary)
        };
        let prefix = if index == selected { "▶ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(prefix, style),
            Span::styled(row.as_str(), style),
        ]));
    }
    if rows.is_empty() {
        lines.push(Line::from(Span::styled(
            "(no matches)",
            Style::default().fg(theme.text_muted),
        )));
    }
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

/// The model catalog offered by the model picker modal.
///
/// Rows are `"{name} ({provider})"` strings and are filtered by the user's
/// typed filter before rendering. Wired to a live provider catalog in a
/// later unit.
pub fn model_picker_rows() -> Vec<String> {
    vec![
        "claude-3-7-sonnet (Anthropic)".to_string(),
        "claude-3-5-sonnet (Anthropic)".to_string(),
        "gpt-4o (OpenAI)".to_string(),
        "o3-mini (OpenAI)".to_string(),
        "gemini-2.5-pro (Gemini)".to_string(),
        "gemini-2.5-flash (Gemini)".to_string(),
        "wirellm/main (WireLLM Gateway)".to_string(),
    ]
}

/// Returns `rows` filtered to those containing `filter` as a case
/// insensitive substring. An empty filter returns every row.
pub fn filtered_rows(rows: &[String], filter: &str) -> Vec<String> {
    if filter.is_empty() {
        return rows.to_vec();
    }
    let needle = filter.to_lowercase();
    rows.iter()
        .filter(|row| row.to_lowercase().contains(&needle))
        .cloned()
        .collect()
}

/// Returns the model picker rows matching `filter` (case insensitive
/// substring match on the full `"{name} ({provider})"` row).
pub fn filtered_models(filter: &str) -> Vec<String> {
    filtered_rows(&model_picker_rows(), filter)
}

/// Returns the number of rows a list-based modal shows for `filter`, or
/// `0` for non-list modals such as [`TuiModal::Help`].
pub fn modal_row_count(modal: &TuiModal, filter: &str) -> usize {
    match modal {
        TuiModal::ModelPicker => filtered_models(filter).len(),
        TuiModal::Sessions => filtered_rows(&session_rows(), filter).len(),
        TuiModal::Help | TuiModal::Overseer | TuiModal::Question(_) => 0,
    }
}

/// Demo session rows (id · project tag). Wired to the session store in a
/// later unit.
fn session_rows() -> Vec<String> {
    vec![
        "sess-0001 · project mahcode".to_string(),
        "sess-0002 · project web".to_string(),
        "sess-0003 · project docs".to_string(),
    ]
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
                Span::styled(format!("  {recipe}"), Style::default().fg(theme.text_primary)),
            ])
        })
        .collect();
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

/// Render a question: prompt, selectable options, and the write-in buffer.
fn render_question(
    inner: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    question: &QuestionState,
) {
    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(
            question.prompt.as_str(),
            Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    for (index, option) in question.options.iter().enumerate() {
        let marker = if question.is_selected(index) { "[x]" } else { "[ ]" };
        lines.push(Line::from(vec![
            Span::styled(
                marker,
                Style::default()
                    .fg(if question.is_selected(index) {
                        theme.accent
                    } else {
                        theme.text_muted
                    }),
            ),
            Span::styled(format!("  {option}"), Style::default().fg(theme.text_primary)),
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
        Span::styled(question.buffer.as_str(), Style::default().fg(theme.text_primary)),
    ]));
    Paragraph::new(Text::from(lines)).render(inner, buf);
}

#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
