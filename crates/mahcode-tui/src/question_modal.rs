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
    /// Whether the custom-answer caret is visible in the current blink phase.
    pub cursor_visible: bool,
    /// Number of render ticks elapsed in the current caret blink phase.
    pub cursor_blink_ticks: u8,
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
        self.focused = if delta < 0 {
            self.focused.saturating_sub(delta.unsigned_abs())
        } else {
            self.focused.saturating_add(delta as usize)
        }
        .min(self.options.len());
    }

    /// Advances the custom-answer caret's blink phase.
    pub fn tick(&mut self) {
        self.cursor_blink_ticks = self.cursor_blink_ticks.saturating_add(1);
        if self.cursor_blink_ticks >= 15 {
            self.cursor_blink_ticks = 0;
            self.cursor_visible = !self.cursor_visible;
        }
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
    popup: Rect,
    buf: &mut Buffer,
    theme: &TuiTheme,
    question: &QuestionState,
) {
    // Questions are a bottom sheet, not a centered dialog. Paint its surface
    // explicitly so it cleanly covers the composer while leaving the status
    // row unobstructed.
    for y in popup.y..popup.y.saturating_add(popup.height) {
        for x in popup.x..popup.x.saturating_add(popup.width) {
            buf[(x, y)].set_style(Style::default().bg(theme.surface));
        }
        if popup.width > 0 {
            let rail = &mut buf[(popup.x, y)];
            rail.set_symbol("│");
            rail.set_style(Style::default().fg(theme.border_active).bg(theme.surface));
        }
    }

    let inner = Rect::new(
        popup
            .x
            .saturating_add(3)
            .min(popup.x.saturating_add(popup.width)),
        popup.y,
        popup.width.saturating_sub(5),
        popup.height,
    );
    if inner.width == 0 || inner.height == 0 {
        return;
    }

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
            if question.title.is_empty() {
                "Questions"
            } else {
                question.title.as_str()
            },
            Style::default().fg(theme.text_muted),
        )),
        Line::from(""),
        Line::from(Span::styled(
            question.prompt.as_str(),
            Style::default()
                .fg(theme.border_active)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    for (index, option) in question.options.iter().enumerate() {
        let focused = question.focused == index;
        lines.push(Line::from(vec![
            Span::styled(
                format!("{}{}. ", if focused { "› " } else { "  " }, index + 1),
                Style::default().fg(if focused || question.is_selected(index) {
                    theme.accent
                } else {
                    theme.text_muted
                }),
            ),
            Span::styled(
                option.label.as_str(),
                Style::default()
                    .fg(if focused || question.is_selected(index) {
                        theme.border_active
                    } else {
                        theme.text_primary
                    })
                    .add_modifier(if focused {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            if option.recommended {
                Span::styled("  Recommended", Style::default().fg(theme.accent))
            } else {
                Span::raw("")
            },
        ]));
        if !option.description.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("     {}", option.description),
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
    let custom_focused = question.focused == question.options.len();
    lines.push(Line::from(vec![
        Span::styled(
            format!(
                "{}{}. ",
                if custom_focused { "› " } else { "  " },
                question.options.len() + 1
            ),
            Style::default().fg(if custom_focused {
                theme.accent
            } else {
                theme.text_muted
            }),
        ),
        Span::styled(
            "Type your own answer",
            Style::default()
                .fg(if custom_focused {
                    theme.border_active
                } else {
                    theme.text_primary
                })
                .add_modifier(if custom_focused {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
    ]));
    if !question.buffer.is_empty() {
        let cursor = question.cursor.min(question.buffer.len());
        let cursor = (0..=cursor)
            .rev()
            .find(|index| question.buffer.is_char_boundary(*index))
            .unwrap_or(0);
        let mut spans = vec![Span::styled(
            "     > ",
            Style::default().fg(theme.text_muted),
        )];
        spans.push(Span::styled(
            &question.buffer[..cursor],
            Style::default().fg(theme.text_primary),
        ));
        if custom_focused && question.cursor_visible {
            spans.push(Span::styled("█", Style::default().fg(theme.border_active)));
        }
        spans.push(Span::styled(
            &question.buffer[cursor..],
            Style::default().fg(theme.text_primary),
        ));
        lines.push(Line::from(spans));
    } else if custom_focused {
        lines.push(Line::from(vec![
            Span::styled("     > ", Style::default().fg(theme.text_muted)),
            Span::styled(
                if question.cursor_visible { "█" } else { " " },
                Style::default().fg(theme.border_active),
            ),
        ]));
    }
    lines.push(Line::from(""));
    let footer = if inner.width < 48 {
        Line::from(Span::styled(
            "↑↓ move  tab preview  enter  esc",
            Style::default().fg(theme.text_muted),
        ))
    } else {
        Line::from(vec![
            Span::styled("↑↓", Style::default().fg(theme.border_active)),
            Span::styled(" select   ", Style::default().fg(theme.text_muted)),
            Span::styled("enter", Style::default().fg(theme.border_active)),
            Span::styled(" select   ", Style::default().fg(theme.text_muted)),
            Span::styled("tab", Style::default().fg(theme.border_active)),
            Span::styled(" preview   ", Style::default().fg(theme.text_muted)),
            Span::styled("esc", Style::default().fg(theme.border_active)),
            Span::styled(" dismiss", Style::default().fg(theme.text_muted)),
        ])
    };

    let focus_line = question_focus_line(question, inner.width);
    let total_rows = lines
        .iter()
        .map(|line| wrapped_rows(line, inner.width))
        .sum::<u16>();
    let viewport_height = inner.height.saturating_sub(2);
    let scroll = focus_line
        .saturating_sub(viewport_height / 2)
        .min(total_rows.saturating_sub(viewport_height));
    let viewport = Rect::new(inner.x, inner.y, inner.width, viewport_height);
    Paragraph::new(Text::from(lines))
        .wrap(ratatui::widgets::Wrap { trim: true })
        .scroll((scroll, 0))
        .render(viewport, buf);
    if inner.height >= 2 {
        let footer_area = Rect::new(
            inner.x,
            inner.y.saturating_add(inner.height).saturating_sub(1),
            inner.width,
            1,
        );
        Paragraph::new(footer).render(footer_area, buf);
    }
}

/// Returns a bottom-anchored sheet sized to its content, clipped to the
/// area above the one-row status bar and its preceding gap.
pub(super) fn question_rect(area: Rect, question: &QuestionState) -> Rect {
    // Align the sheet's edges with the transcript viewport's one-column
    // margins instead of centering a narrower card independently.
    let x = area
        .x
        .saturating_add(1)
        .min(area.x.saturating_add(area.width));
    let width = area.width.saturating_sub(2);
    let content_width = width.saturating_sub(5).max(1);
    let rows = question_lines(question, content_width)
        .iter()
        .map(|line| wrapped_rows(line, content_width))
        .sum::<u16>();
    let available = area.height.saturating_sub(2);
    let height = rows.saturating_add(2).min(available);
    Rect::new(
        x,
        area.y
            .saturating_add(area.height.saturating_sub(2).saturating_sub(height)),
        width,
        height,
    )
}

fn question_focus_line(question: &QuestionState, width: u16) -> u16 {
    let lines = question_lines(question, width);
    let mut row = lines
        .iter()
        .take(4)
        .map(|line| wrapped_rows(line, width))
        .sum::<u16>();
    let focus_index = question.focused.min(question.options.len());
    for (index, option) in question.options.iter().take(focus_index).enumerate() {
        row = row.saturating_add(wrapped_rows(&option_label_line(index, option), width));
        if !option.description.is_empty() {
            row = row.saturating_add(wrapped_rows(
                &Line::raw(format!("     {}", option.description)),
                width,
            ));
        }
    }
    if question.focused == question.options.len() {
        row.saturating_add(1)
    } else {
        row
    }
}

fn question_lines(question: &QuestionState, width: u16) -> Vec<Line<'static>> {
    let custom_focused = question.focused == question.options.len();
    let mut lines = vec![
        Line::raw(
            if question.title.is_empty() {
                "Questions"
            } else {
                question.title.as_str()
            }
            .to_string(),
        ),
        Line::raw(""),
        Line::raw(question.prompt.clone()),
        Line::raw(""),
    ];
    for (index, option) in question.options.iter().enumerate() {
        lines.push(option_label_line(index, option));
        if !option.description.is_empty() {
            lines.push(Line::raw(format!("     {}", option.description)));
        }
    }
    lines.push(Line::raw(format!(
        "  {}. Type your own answer",
        question.options.len() + 1
    )));
    if !question.buffer.is_empty() || custom_focused {
        lines.push(Line::raw(format!("     > {}", question.buffer)));
    }
    lines.push(Line::raw(""));
    lines.push(Line::raw(if width < 48 {
        "↑↓ move  tab preview  enter  esc"
    } else {
        "↑↓ select   enter select   tab preview   esc dismiss"
    }));
    lines
}

fn option_label_line(index: usize, option: &QuestionOption) -> Line<'static> {
    let marker = if option.recommended {
        "  Recommended"
    } else {
        ""
    };
    Line::raw(format!("  {}. {}{}", index + 1, option.label, marker))
}

fn wrapped_rows(line: &Line<'_>, width: u16) -> u16 {
    if width == 0 {
        return 0;
    }
    let line_width = line.width() as u16;
    line_width.max(1).div_ceil(width)
}
