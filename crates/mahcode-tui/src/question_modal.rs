//! Structured question modal state and rendering.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget};

use crate::theme::TuiTheme;

/// A selectable answer in a structured question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionOption {
    /// Text included in the answer when selected.
    pub label: String,
    /// Supporting text displayed below the option label.
    pub description: String,
    /// Whether this option should be selected when the question opens.
    pub recommended: bool,
}

impl QuestionOption {
    /// Creates a question option with no description or recommendation.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            description: String::new(),
            recommended: false,
        }
    }

    /// Adds muted supporting text beneath the option label.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Marks this option as recommended and selected initially.
    pub fn recommended(mut self) -> Self {
        self.recommended = true;
        self
    }
}

/// Interaction mode for [`QuestionState`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuestionMode {
    /// A model question requires review before submission.
    #[default]
    Interactive,
    /// A simple rename prompt submits its text immediately on Enter.
    Rename,
}

/// State for [`crate::modals::TuiModal::Question`]: a title and prompt, selectable options,
/// optional multi-select, and a write-in buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestionState {
    /// Modal title shown in the header block.
    pub title: String,
    /// Prompt shown above the options.
    pub prompt: String,
    /// Selectable options.
    pub options: Vec<QuestionOption>,
    /// Whether more than one option may be selected.
    pub multi: bool,
    /// Indices of selected options.
    pub selected: Vec<usize>,
    /// Write-in buffer holding the free-form answer.
    pub buffer: String,
    /// Cursor position as a byte index into `buffer`.
    pub cursor: usize,
    /// Index of the option currently highlighted for navigation.
    pub focused: usize,
    /// Whether the composed answer preview is visible.
    pub preview: bool,
    /// Whether this is the legacy rename prompt with immediate Enter submit.
    pub mode: QuestionMode,
}

impl QuestionState {
    /// Creates a single-choice question with the given title, prompt, and
    /// options.
    pub fn single(
        title: impl Into<String>,
        prompt: impl Into<String>,
        options: Vec<String>,
    ) -> Self {
        Self::from_prompt(
            title,
            prompt,
            options.into_iter().map(QuestionOption::new).collect(),
            false,
        )
    }

    /// Creates a model-facing question with structured choices.
    /// Recommended options are selected initially. For a single-choice
    /// question, only the first recommended option is selected.
    pub fn from_prompt(
        title: impl Into<String>,
        prompt: impl Into<String>,
        options: Vec<QuestionOption>,
        multi: bool,
    ) -> Self {
        let selected = options
            .iter()
            .enumerate()
            .filter_map(|(index, option)| option.recommended.then_some(index))
            .take(if multi { usize::MAX } else { 1 })
            .collect::<Vec<_>>();
        let focused = selected.first().copied().unwrap_or(0);
        Self {
            title: title.into(),
            prompt: prompt.into(),
            options,
            multi,
            selected,
            focused,
            ..Default::default()
        }
    }

    /// Creates the immediate-submit prompt used to rename a session.
    pub fn rename(title: impl Into<String>, prompt: impl Into<String>, value: String) -> Self {
        let cursor = value.len();
        Self {
            title: title.into(),
            prompt: prompt.into(),
            buffer: value,
            cursor,
            mode: QuestionMode::Rename,
            ..Default::default()
        }
    }

    /// Inserts `c` at the current write-in cursor.
    pub fn insert_char(&mut self, c: char) {
        self.buffer.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    /// Removes the character before the write-in cursor, if any.
    pub fn backspace(&mut self) -> Option<char> {
        if self.cursor == 0 || self.cursor > self.buffer.len() {
            return None;
        }
        let start = self.buffer[..self.cursor].char_indices().next_back()?.0;
        let c = self.buffer[start..self.cursor].chars().next()?;
        self.buffer.replace_range(start..self.cursor, "");
        self.cursor = start;
        Some(c)
    }

    /// Returns `true` if the option at `index` is selected.
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    /// Moves the option highlight in the requested direction.
    pub fn move_focus(&mut self, delta: isize) {
        if self.options.is_empty() {
            self.focused = 0;
            return;
        }
        self.focused = if delta < 0 {
            self.focused.saturating_sub(delta.unsigned_abs())
        } else {
            self.focused.saturating_add(delta as usize)
        }
        .min(self.options.len() - 1);
    }

    /// Toggles the highlighted option. Single-choice questions replace the
    /// current selection; multi-choice questions toggle only the focused row.
    pub fn toggle_focused(&mut self) {
        if self.focused >= self.options.len() {
            return;
        }
        if self.multi {
            if let Some(position) = self.selected.iter().position(|&i| i == self.focused) {
                self.selected.remove(position);
            } else {
                self.selected.push(self.focused);
                self.selected.sort_unstable();
            }
        } else if self.is_selected(self.focused) {
            self.selected.clear();
        } else {
            self.selected.clear();
            self.selected.push(self.focused);
        }
    }

    /// Composes selected choices and free text in a readable, stable format.
    pub fn preview_answer(&self) -> String {
        let mut sections = Vec::new();
        let labels = self
            .selected
            .iter()
            .filter_map(|&index| self.options.get(index))
            .map(|option| format!("- {}", option.label))
            .collect::<Vec<_>>();
        if !labels.is_empty() {
            sections.push(format!("Selected options:\n{}", labels.join("\n")));
        }
        let free_text = self.buffer.trim();
        if !free_text.is_empty() {
            sections.push(format!("Free-text answer:\n{free_text}"));
        }
        sections.join("\n\n")
    }

    /// Returns the final answer for the parent to submit, if it contains any
    /// selected choice or non-whitespace write-in text.
    pub fn take_answer(&self) -> Option<String> {
        let answer = self.preview_answer();
        (!answer.is_empty()).then_some(answer)
    }
}

pub(super) fn render_question(
    inner: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    question: &QuestionState,
) {
    if question.preview {
        let answer = question.preview_answer();
        let lines = vec![
            Line::from(Span::styled(
                question.prompt.as_str(),
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                if answer.is_empty() {
                    "No answer selected".to_string()
                } else {
                    answer
                },
                Style::default().fg(theme.text_primary),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Tab: edit    Enter: submit    Esc: edit",
                Style::default().fg(theme.text_muted),
            )),
        ];
        Paragraph::new(Text::from(lines))
            .wrap(ratatui::widgets::Wrap { trim: true })
            .render(inner, buf);
        return;
    }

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
                format!(
                    "{}{}",
                    if question.focused == index {
                        "›"
                    } else {
                        " "
                    },
                    marker
                ),
                Style::default().fg(if question.is_selected(index) {
                    theme.accent
                } else {
                    theme.text_muted
                }),
            ),
            Span::styled(
                format!("  {}", option.label),
                Style::default().fg(theme.text_primary).add_modifier(
                    if question.focused == index {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    },
                ),
            ),
            if option.recommended {
                Span::styled("  Recommended", Style::default().fg(theme.accent))
            } else {
                Span::raw("")
            },
        ]));
        if !option.description.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("      {}", option.description),
                Style::default().fg(theme.text_muted),
            )));
        }
    }
    if question.options.is_empty() {
        lines.push(Line::from(Span::styled(
            "(no options)",
            Style::default().fg(theme.text_muted),
        )));
    }
    lines.push(Line::from(vec![
        Span::styled("> ", Style::default().fg(theme.border_active)),
        Span::styled(
            question.buffer.as_str(),
            Style::default().fg(theme.text_primary),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        "Enter select · Tab preview · Esc close",
        Style::default().fg(theme.text_muted),
    )));
    Paragraph::new(Text::from(lines))
        .wrap(ratatui::widgets::Wrap { trim: true })
        .render(inner, buf);
}
