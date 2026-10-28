//! Floating autocomplete for discovered workspace skills.

use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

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

/// Filter skill names by a case-insensitive prefix.
pub fn filter_skills(catalog: &[SkillSuggestion], query: &str) -> Vec<SkillSuggestion> {
    let query = query.to_lowercase();
    let mut matches: Vec<_> = catalog
        .iter()
        .filter(|skill| skill.name.to_lowercase().starts_with(&query))
        .cloned()
        .collect();
    matches.sort_by(|left, right| left.name.cmp(&right.name));
    matches
}

/// Floating popup displaying a skill name, its description, and source path.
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
        let max_x = inner.x.saturating_add(inner.width);
        for (index, skill) in self.state.matches.iter().enumerate() {
            let row = inner.y.saturating_add((index * 3) as u16);
            if row + 2 >= max_y {
                break;
            }
            let selected = index == self.state.selected;
            let name_style = if selected {
                Style::default()
                    .fg(self.theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(self.theme.text_primary)
            };
            let prefix = if selected { "▶ @" } else { "  @" };
            write_line(
                buf,
                inner.x,
                row,
                max_x,
                &format!("{prefix}{}", skill.name),
                name_style,
            );
            write_line(
                buf,
                inner.x.saturating_add(2),
                row.saturating_add(1),
                max_x,
                &skill.description,
                Style::default().fg(self.theme.text_muted),
            );
            write_line(
                buf,
                inner.x.saturating_add(2),
                row.saturating_add(2),
                max_x,
                &format!("Found at: {}", skill.source_dir.display()),
                Style::default().fg(self.theme.text_muted),
            );
        }
    }
}

fn write_line(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, text: &str, style: Style) {
    for ch in text.chars().flat_map(char::escape_default) {
        if x >= max_x {
            break;
        }
        buf[(x, y)].set_char(ch).set_style(style);
        x = x.saturating_add(1);
    }
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
