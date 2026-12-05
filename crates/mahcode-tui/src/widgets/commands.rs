//! Floating slash-command autocomplete popup shown above the input bar.
//!
//! When the input buffer starts with `/`, [`CommandSuggestionsWidget`]
//! renders a filtered, bordered list of commands floating directly above
//! the input box. The top match is highlighted with a `▶ ` prefix in the
//! theme accent color; `Enter` executes the selected command, `Tab`
//! autocompletes it into the buffer, and `Up`/`Down` navigate the list.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, Clear, Widget};

use crate::theme::TuiTheme;

/// One entry in the slash-command catalog.
///
/// `command` is the primary trigger (with the leading `/`). `aliases` are
/// additional triggers that resolve to the same command (e.g. `/models`
/// resolves to `/model`). `description` is shown in muted text next to the
/// command name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSuggestion {
    /// Primary trigger, e.g. `"/model"`.
    pub command: &'static str,
    /// Alternative triggers resolving to the same command, e.g. `&["/models"]`.
    pub aliases: &'static [&'static str],
    /// Human-readable description shown next to the command.
    pub description: &'static str,
    /// Whether Enter should fill the command into the composer instead of
    /// executing it immediately because it needs additional input.
    pub prefill_on_enter: bool,
}

/// The full slash-command catalog, in display order.
///
/// The first entry is the top match shown when the user types a bare `/`.
pub const COMMAND_CATALOG: &[CommandSuggestion] = &[
    CommandSuggestion {
        command: "/model",
        aliases: &["/models"],
        description: "Select active LLM model",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/sessions",
        aliases: &[],
        description: "Search and switch sessions",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/new",
        aliases: &[],
        description: "Start a new session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/rename",
        aliases: &[],
        description: "Rename current session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/delete",
        aliases: &["/delete-session"],
        description: "Delete current session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/compact",
        aliases: &[],
        description: "Trigger context compaction",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/handoff",
        aliases: &[],
        description: "Summarize session and hand off to a new session",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/watchdog",
        aliases: &[],
        description: "Enable or disable the watchdog for this session",
        prefill_on_enter: true,
    },
    CommandSuggestion {
        command: "/clear",
        aliases: &[],
        description: "Clear terminal transcript",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/refresh-models",
        aliases: &["/refresh-providers"],
        description: "Force refresh remote model providers and model cache",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/help",
        aliases: &[],
        description: "View keybindings cheatsheet",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/exit",
        aliases: &["/quit"],
        description: "Exit the harness",
        prefill_on_enter: false,
    },
    CommandSuggestion {
        command: "/navigation",
        aliases: &["/nav", "/sidebar"],
        description: "Toggle navigation sidebar (on/off)",
        prefill_on_enter: false,
    },
];

/// Live state of the floating suggestions popup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandSuggestionState {
    /// Whether the popup is visible (the input buffer starts with `/`).
    pub active: bool,
    /// Commands matching the text typed after `/`, in catalog order.
    pub matches: Vec<CommandSuggestion>,
    /// Zero-based selected row within `matches`.
    pub selected: usize,
}

impl CommandSuggestionState {
    /// Creates an inactive, empty state.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Filters `catalog` to commands matching `query` (the text typed after `/`).
///
/// Matching is case-insensitive. A command matches when its primary trigger or
/// any of its aliases starts with `query`. When no trigger has `query` as a
/// prefix, a substring fallback is used so e.g. `"on"` still finds
/// `/sessions`. An empty query returns the entire catalog.
pub fn filter_commands(catalog: &[CommandSuggestion], query: &str) -> Vec<CommandSuggestion> {
    if query.is_empty() {
        return catalog.to_vec();
    }

    let needle = query.to_lowercase();
    let starts_with = |suggestion: &CommandSuggestion| -> bool {
        strip_prefix_slash(suggestion.command)
            .to_lowercase()
            .starts_with(&needle)
            || suggestion.aliases.iter().any(|alias| {
                strip_prefix_slash(alias)
                    .to_lowercase()
                    .starts_with(&needle)
            })
    };

    let mut matches: Vec<CommandSuggestion> = catalog
        .iter()
        .filter(|suggestion| starts_with(suggestion))
        .cloned()
        .collect();
    if matches.is_empty() {
        matches = catalog
            .iter()
            .filter(|suggestion| {
                strip_prefix_slash(suggestion.command)
                    .to_lowercase()
                    .contains(&needle)
                    || suggestion
                        .aliases
                        .iter()
                        .any(|alias| strip_prefix_slash(alias).to_lowercase().contains(&needle))
            })
            .cloned()
            .collect();
    }
    matches
}

/// Strips a leading `/` from a command trigger, returning the bare name.
fn strip_prefix_slash(s: &str) -> &str {
    s.strip_prefix('/').unwrap_or(s)
}

/// Rectangle for the suggestions popup floating directly above `input`.
///
/// The popup is `row_count + 2` rows tall (one row per match plus the block
/// borders), spans the full width of the input bar, and bottom-aligns with
/// the top edge of `input`. It is clamped so it never crosses above `floor_y`
/// (the bottom of the header band) and never overlaps the input itself.
/// Returns `None` when there is no room to render even a minimal popup.
pub fn suggestion_popup_rect(input: Rect, row_count: usize, floor_y: u16) -> Option<Rect> {
    let height = (row_count + 2).clamp(3, usize::from(u16::MAX)) as u16;
    let y = input.y.saturating_sub(height).max(floor_y);
    let height = input.y.saturating_sub(y);
    if height < 3 {
        return None;
    }
    Some(Rect::new(input.x, y, input.width, height))
}

/// The floating command suggestions widget.
pub struct CommandSuggestionsWidget<'a> {
    /// Live suggestion state (filtered matches + selection).
    pub state: &'a CommandSuggestionState,
    /// Theme used for all colors.
    pub theme: &'a TuiTheme,
}

impl<'a> Widget for CommandSuggestionsWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // Blank out everything underneath so transcript content cannot bleed
        // through the floating block.
        Clear.render(area, buf);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.theme.border))
            .style(Style::default().bg(self.theme.surface));
        let inner = block.inner(area);
        block.render(area, buf);
        if inner.height == 0 || inner.width == 0 || self.state.matches.is_empty() {
            return;
        }

        let max_x = inner.x.saturating_add(inner.width);
        let muted = Style::default().fg(self.theme.text_muted);
        let accent = Style::default()
            .fg(self.theme.accent)
            .add_modifier(Modifier::BOLD);
        for (index, suggestion) in self.state.matches.iter().enumerate() {
            let row_y = inner.y.saturating_add(index as u16);
            if row_y >= inner.y.saturating_add(inner.height) {
                break;
            }
            let selected = index == self.state.selected;

            let (prefix, prefix_style) = if selected {
                ("▶ ", accent)
            } else {
                ("  ", muted)
            };
            let name_style = if selected {
                accent
            } else {
                Style::default().fg(self.theme.text_primary)
            };

            let mut x = inner.x;
            x = write_text(buf, x, row_y, max_x, prefix, prefix_style);
            x = write_text(buf, x, row_y, max_x, suggestion.command, name_style);
            x = write_text(buf, x, row_y, max_x, "  ", Style::default());

            // Description: muted, truncated at a character boundary to fit.
            let remaining = max_x.saturating_sub(x) as usize;
            let mut desc_end = suggestion.description.len().min(remaining);
            while desc_end > 0 && !suggestion.description.is_char_boundary(desc_end) {
                desc_end -= 1;
            }
            let desc_end_x = write_text(
                buf,
                x,
                row_y,
                max_x,
                &suggestion.description[..desc_end],
                muted,
            );
            if desc_end < suggestion.description.len() && desc_end_x < max_x {
                let cell = &mut buf[(desc_end_x, row_y)];
                cell.set_symbol("…");
                cell.set_style(cell.style().patch(muted));
            }
        }
    }
}

/// Writes `text` into `buf` on row `y` starting at column `x`, never writing
/// past `max_x`. Returns the column after the last written character. The
/// card's existing cell backgrounds are preserved: styles are patched on top.
fn write_text(buf: &mut Buffer, mut x: u16, y: u16, max_x: u16, text: &str, style: Style) -> u16 {
    for ch in text.chars() {
        if x >= max_x {
            break;
        }
        let cell = &mut buf[(x, y)];
        cell.set_symbol(&ch.to_string());
        cell.set_style(cell.style().patch(style));
        x = x.saturating_add(1);
    }
    x
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod commands_tests;
