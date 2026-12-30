//! Shared floating popup view for `/` slash commands and `@` mentions.

use rune::{Align, Color, El, ScrollSpec, Shadow, Side, Tx, col, row, text};

use super::super::kit::{Theme, radius, size, space};
use super::super::{State, composer};
use super::{LIST_KEY, MENU_KEY, commands};
use crate::model::commands::CommandSuggestion;

const MAX_HEIGHT: f32 = 320.0;

pub fn view(
    s: &State,
    theme: &Theme,
    box_width: f32,
    window_height: f32,
    narrow: bool,
) -> Option<El> {
    if !commands::is_open(s) {
        return None;
    }
    let (matches, selected) = commands::matches_and_selected(s);
    let list_label = "Slash commands";
    let rows = slash_rows(theme, &matches, selected);
    let footer = (!narrow).then_some("↑↓ navigate · Tab complete · Enter run · Esc close");

    let avail = (window_height - theme.insets.top - theme.insets.bottom_or_keyboard() - 120.0)
        .max(120.0);
    let max_h = MAX_HEIGHT.min(avail);

    let list = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(4.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .role("listbox")
        .label(list_label)
        .children(rows);

    let mut surface = col()
        .key(MENU_KEY)
        .w(box_width.max(200.0))
        .max_h(max_h)
        .min_h(0.0)
        .fill(theme.panel)
        .border(1.0, theme.border)
        .radius(radius::XL)
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .child(list);

    if let Some(hint) = footer {
        surface = surface.child(
            row()
                .w_full()
                .shrink_by(0.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .px(space::M)
                .py(6.0)
                .child(
                    text(hint)
                        .font(theme.text(11.0, 400.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        );
    }

    Some(surface.anchored_fit(composer::BOX, Side::Top, Align::Start, space::S))
}

fn slash_rows(theme: &Theme, matches: &[&'static CommandSuggestion], selected: usize) -> Vec<El> {
    if matches.is_empty() {
        return vec![
            row().w_full().px(space::M).py(space::M).child(
                text("No matching command")
                    .font(theme.text(size::UI, 400.0))
                    .color(theme.muted),
            ),
        ];
    }

    matches
        .iter()
        .enumerate()
        .map(|(idx, &suggestion)| {
            let is_selected = idx == selected;
            let cmd_color = if is_selected { theme.accent } else { theme.fg };
            let bg = if is_selected {
                theme.accent.alpha(0.10)
            } else {
                Color::TRANSPARENT
            };
            let mut cmd_row = row().shrink_by(0.0).center_y().child(
                text(suggestion.command)
                    .font(theme.mono(13.0))
                    .color(cmd_color),
            );
            if suggestion.prefill_on_enter {
                cmd_row = cmd_row.child(
                    text(" on|off")
                        .font(theme.mono(13.0))
                        .color(theme.faint),
                );
            }
            let mut line = row()
                .key(commands::slash_row_key(suggestion.command))
                .w_full()
                .min_h(40.0)
                .px(space::M)
                .py(space::S)
                .gap(space::M)
                .radius(radius::M)
                .center_y()
                .fill(bg)
                .hover_fill(if is_selected {
                    theme.accent.alpha(0.12)
                } else {
                    theme.raised
                })
                .role("option")
                .a11y_selected(is_selected)
                .label(format!("{} — {}", suggestion.command, suggestion.description))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    commands::accept_suggestion(s, suggestion, tx);
                })
                .child(cmd_row)
                .child(
                    text(suggestion.description)
                        .font(theme.text(13.0, 400.0))
                        .color(theme.muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                );
            if !suggestion.aliases.is_empty() {
                line = line.child(
                    text(suggestion.aliases.join(" "))
                        .font(theme.mono(11.0))
                        .color(theme.faint)
                        .shrink_by(0.0),
                );
            }
            line
        })
        .collect()
}
