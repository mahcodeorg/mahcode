//! Unit tests for the floating command suggestions widget.

use super::*;

fn model() -> CommandSuggestion {
    CommandSuggestion {
        command: "/model",
        aliases: &["/models"],
        description: "Select active LLM model",
        prefill_on_enter: false,
    }
}

fn sessions() -> CommandSuggestion {
    CommandSuggestion {
        command: "/sessions",
        aliases: &[],
        description: "Search and switch sessions",
        prefill_on_enter: false,
    }
}

#[test]
fn filter_commands_returns_entire_catalog_for_empty_query() {
    let all = filter_commands(COMMAND_CATALOG, "");
    assert_eq!(all.len(), 13);
    assert_eq!(all[0].command, "/model");
    assert_eq!(all[2].command, "/new");
    assert_eq!(all[3].command, "/rename");
    assert_eq!(all[4].command, "/delete");
    assert_eq!(all[6].command, "/handoff");
    assert_eq!(all[7].command, "/watchdog");
    assert_eq!(all[8].command, "/clear");
    assert_eq!(all[9].command, "/refresh-models");
    assert_eq!(all[10].command, "/help");
    assert_eq!(all[11].command, "/exit");
    assert_eq!(all[12].command, "/navigation");
    assert!(all.iter().all(|command| command.command != "/overseer"));
}

#[test]
fn filter_commands_matches_delete_and_aliases() {
    let matches = filter_commands(COMMAND_CATALOG, "del");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].command, "/delete");

    let alias = filter_commands(COMMAND_CATALOG, "delete-session");
    assert_eq!(alias.len(), 1);
    assert_eq!(alias[0].command, "/delete");
}

#[test]
fn filter_commands_matches_refresh_models_and_aliases() {
    let matches = filter_commands(COMMAND_CATALOG, "refresh-mod");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].command, "/refresh-models");

    let alias = filter_commands(COMMAND_CATALOG, "refresh-providers");
    assert_eq!(alias.len(), 1);
    assert_eq!(alias[0].command, "/refresh-models");
}

#[test]
fn filter_commands_matches_primary_command_prefix() {
    let matches = filter_commands(COMMAND_CATALOG, "sess");
    assert_eq!(matches, vec![sessions()]);
}

#[test]
fn filter_commands_matches_alias() {
    let matches = filter_commands(COMMAND_CATALOG, "models");
    assert_eq!(matches, vec![model()]);
}

#[test]
fn filter_commands_is_case_insensitive() {
    assert_eq!(filter_commands(COMMAND_CATALOG, "MODEL"), vec![model()]);
    assert_eq!(filter_commands(COMMAND_CATALOG, "Sessions"), vec![sessions()]);
}

#[test]
fn filter_commands_unknown_returns_empty() {
    assert!(filter_commands(COMMAND_CATALOG, "zqz").is_empty());
}

#[test]
fn filter_commands_substring_fallback() {
    // No command starts with "tch"; "/watchdog" contains it.
    let matches = filter_commands(COMMAND_CATALOG, "tch");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].command, "/watchdog");
}

#[test]
fn suggestion_state_defaults_to_inactive() {
    let state = CommandSuggestionState::new();
    assert!(!state.active);
    assert!(state.matches.is_empty());
    assert_eq!(state.selected, 0);
}

fn buf_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
}

#[test]
fn suggestions_widget_renders_all_commands_with_top_selected() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 60, 14);
    let mut buf = Buffer::empty(area);

    let state = CommandSuggestionState {
        active: true,
        matches: filter_commands(COMMAND_CATALOG, ""),
        selected: 0,
    };

    CommandSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buf);

    let text = buf_text(&buf);
    assert!(text.contains("▶ /model"));
    assert!(text.contains("Select active LLM model"));
    assert!(text.contains("  /sessions"));
    assert!(text.contains("View keybindings cheatsheet"));

    // The highlighted prefix carries the bold accent style (the block's
    // surface background is patched onto the cell, so compare fg/modifier).
    let accent = theme.accent;
    let bold = ratatui::style::Modifier::BOLD;
    let mut found = None;
    for y in 0..area.height {
        for x in 0..area.width {
            if let Some(cell) = buf.cell((x, y)) {
                if cell.symbol() == "▶" {
                    found = Some(cell);
                }
            }
        }
    }
    let cell = found.expect("the highlighted row marker is rendered");
    assert_eq!(cell.style().fg, Some(accent));
    assert!(cell.style().add_modifier.contains(bold));
}

#[test]
fn suggestions_widget_highlights_selected_row() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 60, 10);
    let mut buf = Buffer::empty(area);

    let state = CommandSuggestionState {
        active: true,
        matches: vec![model(), sessions()],
        selected: 1,
    };

    CommandSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buf);

    let text = buf_text(&buf);
    assert!(text.contains("  /model"));
    assert!(text.contains("▶ /sessions"));
    assert!(text.contains("Search and switch sessions"));

    let accent = theme.accent;
    let bold = ratatui::style::Modifier::BOLD;
    let mut found = None;
    for y in 0..area.height {
        for x in 0..area.width {
            if let Some(cell) = buf.cell((x, y)) {
                if cell.symbol() == "▶" {
                    found = Some(cell);
                }
            }
        }
    }
    let cell = found.expect("the highlighted row marker is rendered");
    assert_eq!(cell.style().fg, Some(accent));
    assert!(cell.style().add_modifier.contains(bold));
}

#[test]
fn suggestions_widget_truncates_long_descriptions() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 20, 6);
    let mut buf = Buffer::empty(area);

    let state = CommandSuggestionState {
        active: true,
        matches: vec![CommandSuggestion {
            command: "/model",
            aliases: &[],
            description: "Select active LLM model",
            prefill_on_enter: false,
        }],
        selected: 0,
    };

    CommandSuggestionsWidget {
        state: &state,
        theme: &theme,
    }
    .render(area, &mut buf);

    // Row 1 inside the borders holds "▶ /model ..." truncated to the row width.
    let text = buf_text(&buf);
    assert!(text.contains("▶ /model"));
}
