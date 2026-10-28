//! Floating autocomplete for discovered workspace skills.

use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};

use crate::theme::TuiTheme;

/// Skill metadata returned by the server's session-scoped catalog endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct SkillSuggestion {
    pub name: String,
    pub description: String,
    pub source_dir: PathBuf,
}

/// Live matches and the token range they replace in the input buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkillSuggestionState {
    pub active: bool,
    pub matches: Vec<SkillSuggestion>,
    pub selected: usize,
    pub mention_start: usize,
    pub mention_end: usize,
}

/// Filter skill names by case-insensitive prefix, substring, then subsequence.
pub fn filter_skills(catalog: &[SkillSuggestion], query: &str) -> Vec<SkillSuggestion> {
    let query = query.to_lowercase();
    let mut matches: Vec<_> = catalog
        .iter()
        .filter_map(|skill| {
            let name = skill.name.to_lowercase();
            let rank = if name.starts_with(&query) {
                0
            } else if name.contains(&query) {
                1
            } else if is_subsequence(&query, &name) {
                2
            } else {
                return None;
            };
            Some((rank, name, skill.name.clone(), skill.clone()))
        })
        .collect();
    matches.sort_by(|left, right| (&left.0, &left.1, &left.2).cmp(&(&right.0, &right.1, &right.2)));
    matches.into_iter().map(|(_, _, _, skill)| skill).collect()
}

fn is_subsequence(query: &str, name: &str) -> bool {
    let mut name_chars = name.chars();
    query
        .chars()
        .all(|query_char| name_chars.any(|name_char| name_char == query_char))
}

/// Floating popup displaying a skill name, description, and source path per row.
pub struct SkillSuggestionsWidget<'a> {
    pub state: &'a SkillSuggestionState,
    pub theme: &'a TuiTheme,
}

impl Widget for SkillSuggestionsWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        Clear.render(area, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.theme.border))
            .style(Style::default().bg(self.theme.surface));
        let inner = block.inner(area);
        block.render(area, buf);
        let max_y = inner.y.saturating_add(inner.height);
        for (index, skill) in self.state.matches.iter().enumerate() {
            let row = inner.y.saturating_add(index as u16);
            if row >= max_y {
                break;
            }
            let selected = index == self.state.selected;
            let source = skill.source_dir.display().to_string();
            let line = suggestion_line(skill, &source, inner.width as usize, selected, self.theme);
            Paragraph::new(line).render(Rect::new(inner.x, row, inner.width, 1), buf);
        }
    }
}

fn suggestion_line(
    skill: &SkillSuggestion,
    source: &str,
    width: usize,
    selected: bool,
    theme: &TuiTheme,
) -> Line<'static> {
    let name = printable_text(&format!(
        "{} @{}",
        if selected { "▶" } else { " " },
        skill.name
    ));
    let description: String = skill.description.chars().take(200).collect();
    let description = printable_text(&description);
    let source = printable_text(source);

    let name_budget = width.min((width / 3).max(1));
    let name = truncate_to_width(&name, name_budget);
    let remaining = width.saturating_sub(text_width(&name));
    let gap_width = if remaining >= 4 { 2 } else { 0 };
    let remaining = remaining.saturating_sub(gap_width * 2);
    let source_budget = text_width(&source).min(remaining / 3);
    let description_budget = remaining.saturating_sub(source_budget);
    let description = truncate_to_width(&description, description_budget);
    let source = truncate_to_width(&source, source_budget);
    let gap = " ".repeat(gap_width);
    let name_style = if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_primary)
    };

    Line::from(vec![
        Span::styled(name, name_style),
        Span::raw(gap.clone()),
        Span::styled(description, Style::default().fg(theme.text_muted)),
        Span::raw(gap),
        Span::styled(source, Style::default().fg(theme.success)),
    ])
}

fn printable_text(text: &str) -> String {
    text.chars()
        .flat_map(|character| {
            if character.is_control() {
                character.escape_default().collect::<Vec<_>>()
            } else {
                vec![character]
            }
        })
        .collect()
}

fn text_width(text: &str) -> usize {
    Line::raw(text).width()
}

fn truncate_to_width(text: &str, max_width: usize) -> String {
    if text_width(text) <= max_width {
        return text.to_owned();
    }
    const ELLIPSIS: char = '…';
    let content_width = max_width.saturating_sub(text_width(&ELLIPSIS.to_string()));
    let mut output = String::new();
    let mut output_width = 0;
    for character in text.chars() {
        let character_width = text_width(&character.to_string());
        if output_width + character_width > content_width {
            break;
        }
        output.push(character);
        output_width += character_width;
    }
    if max_width > 0 {
        output.push(ELLIPSIS);
    }
    output
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
