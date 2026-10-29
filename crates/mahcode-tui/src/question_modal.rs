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
    /// Render tick used to blink the free-text caret.
    pub tick: u64,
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
        // The final focusable row is the free-text answer, including when the
        // question has no listed choices.
        let last = self.options.len();
        self.focused = if delta < 0 {
            self.focused.saturating_sub(delta.unsigned_abs())
        } else {
            self.focused.saturating_add(delta as usize)
        }
        .min(last);
    }

    /// Moves the write-in cursor one character left.
    pub fn cursor_left(&mut self) {
        if self.cursor == 0 || self.cursor > self.buffer.len() {
            return;
        }
        let previous = self.buffer[..self.cursor]
            .char_indices()
            .next_back()
            .map(|(index, _)| index);
        if let Some(previous) = previous {
            self.cursor = previous;
        }
    }

    /// Moves the write-in cursor one character right.
    pub fn cursor_right(&mut self) {
        if self.cursor >= self.buffer.len() {
            return;
        }
        if let Some(next) = self.buffer[self.cursor..].chars().next() {
            self.cursor += next.len_utf8();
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
        let lines = preview_render_lines(question, theme);
        let body = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(2),
        );
        Paragraph::new(Text::from(lines))
            .wrap(ratatui::widgets::Wrap { trim: true })
            .render(body, buf);
        render_question_footer(
            inner,
            buf,
            theme,
            "↑↓ choose   Tab edit   Enter submit   Esc edit",
        );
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
    let write_in_focused = question.focused == question.options.len();
    lines.push(Line::from(vec![
        Span::styled(
            format!(
                "{}{}. ",
                if write_in_focused { "› " } else { "  " },
                question.options.len() + 1
            ),
            Style::default().fg(if write_in_focused {
                theme.accent
            } else {
                theme.text_muted
            }),
        ),
        Span::styled(
            "Type your own answer",
            Style::default()
                .fg(if write_in_focused {
                    theme.border_active
                } else {
                    theme.text_primary
                })
                .add_modifier(if write_in_focused {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
    ]));
    if write_in_focused || !question.buffer.is_empty() {
        lines.push(write_in_line(question, theme, write_in_focused));
    }
    lines.push(Line::from(""));
    let footer = if inner.width < 48 {
        Line::from(Span::styled(
            "↑↓ choose  type answer  tab review  esc",
            Style::default().fg(theme.text_muted),
        ))
    } else {
        Line::from(vec![
            Span::styled("↑↓", Style::default().fg(theme.border_active)),
            Span::styled(" choose   ", Style::default().fg(theme.text_muted)),
            Span::styled("type", Style::default().fg(theme.border_active)),
            Span::styled(" custom answer   ", Style::default().fg(theme.text_muted)),
            Span::styled("tab", Style::default().fg(theme.border_active)),
            Span::styled(" review   ", Style::default().fg(theme.text_muted)),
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
        render_question_footer(inner, buf, theme, &footer.to_string());
    }
}

/// Returns a bottom-anchored sheet sized to its content, clipped to the
/// area above the one-row status bar and its preceding gap.
pub(super) fn question_rect(area: Rect, question: &QuestionState) -> Rect {
    // Align the sheet rail with the transcript's one-column inset. Centering
    // this sheet made its left edge drift several columns right of chat cards.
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
    let vertical_padding = if question.preview { 1 } else { 2 };
    let height = rows.saturating_add(vertical_padding).min(available);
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
    row
}

fn question_lines(question: &QuestionState, width: u16) -> Vec<Line<'static>> {
    if question.preview {
        let mut lines = preview_text_lines(question)
            .into_iter()
            .map(Line::raw)
            .collect::<Vec<_>>();
        lines.push(Line::raw(""));
        lines.push(Line::raw("↑↓ choose   Tab edit   Enter submit   Esc edit"));
        return lines;
    }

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
        "{}{}. Type your own answer",
        if question.focused == question.options.len() {
            "› "
        } else {
            "  "
        },
        question.options.len() + 1
    )));
    if question.focused == question.options.len() || !question.buffer.is_empty() {
        lines.push(Line::raw(write_in_measure_text(question)));
    }
    lines.push(Line::raw(""));
    lines.push(Line::raw(if width < 48 {
        "↑↓ choose  type answer  tab review  esc"
    } else {
        "↑↓ choose   type custom answer   tab review   esc dismiss"
    }));
    lines
}

fn write_in_measure_text(question: &QuestionState) -> String {
    if question.buffer.is_empty() {
        "    > █ Write your answer…".to_string()
    } else {
        format!("    > {}", question.buffer)
    }
}

fn write_in_line(question: &QuestionState, theme: &TuiTheme, focused: bool) -> Line<'static> {
    let prefix = Span::styled("    > ", Style::default().fg(theme.text_muted));
    if !focused {
        return Line::from(vec![
            prefix,
            Span::styled(
                question.buffer.clone(),
                Style::default().fg(theme.text_primary),
            ),
        ]);
    }

    let cursor = question.cursor.min(question.buffer.len());
    let cursor = (0..=cursor)
        .rev()
        .find(|index| question.buffer.is_char_boundary(*index))
        .unwrap_or(0);
    let caret = if question.tick % 30 < 18 { "█" } else { " " };
    let caret_style = Style::default().fg(theme.bg).bg(theme.accent);
    if question.buffer.is_empty() {
        Line::from(vec![
            prefix,
            Span::styled(caret, caret_style),
            Span::styled(" Write your answer…", Style::default().fg(theme.text_muted)),
        ])
    } else {
        Line::from(vec![
            prefix,
            Span::styled(
                question.buffer[..cursor].to_string(),
                Style::default().fg(theme.text_primary),
            ),
            Span::styled(caret, caret_style),
            Span::styled(
                question.buffer[cursor..].to_string(),
                Style::default().fg(theme.text_primary),
            ),
        ])
    }
}

fn preview_text_lines(question: &QuestionState) -> Vec<String> {
    let mut lines = vec![question.prompt.clone(), String::new()];
    let selected = question
        .selected
        .iter()
        .filter_map(|index| question.options.get(*index))
        .collect::<Vec<_>>();
    if !selected.is_empty() {
        lines.push("Selected choices".to_string());
        lines.extend(
            selected
                .iter()
                .map(|option| format!("  • {}", option.label)),
        );
    }
    let answer = question.buffer.trim();
    if !answer.is_empty() {
        if !selected.is_empty() {
            lines.push(String::new());
        }
        lines.push("Your answer".to_string());
        lines.push(answer.to_string());
    }
    if selected.is_empty() && answer.is_empty() {
        lines.push("No answer selected".to_string());
    }
    lines
}

fn preview_render_lines(question: &QuestionState, theme: &TuiTheme) -> Vec<Line<'static>> {
    let text_lines = preview_text_lines(question);
    text_lines
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let style = match text.as_str() {
                "Selected choices" | "Your answer" => Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
                _ if index == 0 => Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
                "No answer selected" => Style::default().fg(theme.text_muted),
                _ => Style::default().fg(theme.text_primary),
            };
            Line::from(Span::styled(text, style))
        })
        .collect()
}

fn render_question_footer(inner: Rect, buf: &mut Buffer, theme: &TuiTheme, text: &str) {
    if inner.height == 0 {
        return;
    }
    let footer_area = Rect::new(
        inner.x,
        inner.y.saturating_add(inner.height).saturating_sub(1),
        inner.width,
        1,
    );
    Paragraph::new(Line::from(Span::styled(
        text,
        Style::default().fg(theme.text_muted),
    )))
    .render(footer_area, buf);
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
