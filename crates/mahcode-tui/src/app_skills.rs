//! Input handling for skill mention autocomplete.

use crossterm::event::{KeyCode, KeyEvent};
use mahcode_core::active_skill_mention;

use crate::app::App;
use crate::filter_skills;

/// Handle keys owned by the active skill autocomplete popup.
pub(super) fn handle_skill_suggestion_key(app: &mut App, key: KeyEvent) -> bool {
    if !app.skill_suggestions.active {
        return false;
    }
    match key.code {
        KeyCode::Esc => {
            app.skill_suggestions.active = false;
            app.skill_suggestions.matches.clear();
            true
        }
        KeyCode::Enter | KeyCode::Tab => {
            if let Some(skill) = app
                .skill_suggestions
                .matches
                .get(app.skill_suggestions.selected)
                .cloned()
            {
                let start = app.skill_suggestions.mention_start;
                let end = app.skill_suggestions.mention_end;
                let replacement = format!("@{}", skill.name);
                app.input.buffer.replace_range(start..end, &replacement);
                app.input.cursor = start + replacement.len();
                if app.input.buffer[app.input.cursor..].starts_with(' ') {
                    app.input.cursor += 1;
                } else {
                    app.input.buffer.insert(app.input.cursor, ' ');
                    app.input.cursor += 1;
                }
                app.skill_suggestions = Default::default();
                super::app_modal::refresh_suggestions(app);
                return true;
            }
            if key.code == KeyCode::Enter {
                app.skill_suggestions.active = false;
            }
            false
        }
        KeyCode::Up => {
            app.skill_suggestions.selected = app.skill_suggestions.selected.saturating_sub(1);
            true
        }
        KeyCode::Down => {
            let last = app.skill_suggestions.matches.len().saturating_sub(1);
            app.skill_suggestions.selected = (app.skill_suggestions.selected + 1).min(last);
            true
        }
        _ => false,
    }
}

pub(super) fn refresh_skill_suggestions(app: &mut App) {
    let Some(mention) = active_skill_mention(&app.input.buffer, app.input.cursor) else {
        app.skill_suggestions.active = false;
        app.skill_suggestions.matches.clear();
        app.skill_suggestions.selected = 0;
        return;
    };
    let matches = filter_skills(&app.available_skills, &mention.query);
    let changed = matches != app.skill_suggestions.matches
        || app.skill_suggestions.mention_start != mention.start
        || app.skill_suggestions.mention_end != mention.end;
    app.skill_suggestions.active = true;
    app.skill_suggestions.matches = matches;
    app.skill_suggestions.mention_start = mention.start;
    app.skill_suggestions.mention_end = mention.end;
    if changed {
        app.skill_suggestions.selected = 0;
    } else {
        let last = app.skill_suggestions.matches.len().saturating_sub(1);
        app.skill_suggestions.selected = app.skill_suggestions.selected.min(last);
    }
}
