//! Floating autocomplete for discovered workspace skills.

use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget};

use crate::theme::TuiTheme;

const MAX_VISIBLE_SKILLS: usize = 5;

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

/// Floating popup displaying each skill as a name/location row and description row.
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
        if inner.width == 0 || inner.height == 0 || self.state.matches.is_empty() {
            return;
        }

        let visible_count = (usize::from(inner.height) / 2).clamp(1, MAX_VISIBLE_SKILLS);
        let selected = self
            .state
            .selected
            .min(self.state.matches.len().saturating_sub(1));
        let max_start = self.state.matches.len().saturating_sub(visible_count);
        let start = selected
            .saturating_sub(visible_count.saturating_sub(1))
            .min(max_start);
        let end = start
            .saturating_add(visible_count)
            .min(self.state.matches.len());

        for (visible_index, index) in (start..end).enumerate() {
            let skill = &self.state.matches[index];
            let row = inner
                .y
                .saturating_add((visible_index as u16).saturating_mul(2));
            if row >= max_y {
                break;
            }
            let source = abbreviate_home(&skill.source_dir.display().to_string());
            let (heading, description) = suggestion_lines(
                skill,
                &source,
                inner.width as usize,
                index == selected,
                self.theme,
            );
            Paragraph::new(heading).render(Rect::new(inner.x, row, inner.width, 1), buf);
            let description_y = row.saturating_add(1);
            if description_y < max_y {
                Paragraph::new(description)
                    .render(Rect::new(inner.x, description_y, inner.width, 1), buf);
            }
        }
    }
}

fn suggestion_lines(
    skill: &SkillSuggestion,
    source: &str,
    width: usize,
    selected: bool,
    theme: &TuiTheme,
) -> (Line<'static>, Line<'static>) {
    let name = printable_text(&format!(
        "{} @{}",
        if selected { "▶" } else { " " },
        skill.name
    ));
    let description: String = skill.description.chars().take(200).collect();
    let description = printable_text(&description);
    let source = printable_text(source);

    let source_width = text_width(&source);
    let gap_width = usize::from(width > 4) * 2;
    let name_budget = width.saturating_sub(source_width.min(width / 2) + gap_width);
    let name = truncate_to_width(&name, name_budget);
    let source_budget = width.saturating_sub(text_width(&name) + gap_width);
    let source = truncate_to_width(&source, source_budget);
    let gap = " ".repeat(gap_width);
    let name_style = if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_primary)
    };

    let heading = Line::from(vec![
        Span::styled(name, name_style),
        Span::raw(gap),
        Span::styled(source, Style::default().fg(theme.success)),
    ]);
    let description = truncate_to_width(&description, width.saturating_sub(2));
    let description = Line::from(vec![
        Span::raw("  "),
        Span::styled(description, Style::default().fg(theme.text_muted)),
    ]);
    (heading, description)
}

fn abbreviate_home(source: &str) -> String {
    let Some(home) = std::env::var_os("HOME") else {
        return source.to_owned();
    };
    abbreviate_home_from(source, &home.to_string_lossy())
}

fn abbreviate_home_from(source: &str, home: &str) -> String {
    if source == home {
        "~".to_owned()
    } else if let Some(suffix) = source.strip_prefix(home)
        && suffix.starts_with(std::path::MAIN_SEPARATOR)
    {
        format!("~{suffix}")
    } else {
        source.to_owned()
    }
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
