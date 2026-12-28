//! The bots list.

use rune::{El, ScrollSpec, col, row, text};

use super::kit::{self, avatar, radius, size, space};
use super::{State, Theme};
use crate::model::types::Bot;

pub const WIDTH: f32 = 304.0;

/// A bot's picture and the mood it shows.
pub fn face(bot: &Bot) -> avatar::Face<'_> {
    let mood = if bot.compacting {
        avatar::Mood::Sleepy
    } else if bot.attention.is_some() {
        avatar::Mood::Asking
    } else if bot.running() {
        avatar::Mood::Thinking
    } else if bot.unread {
        avatar::Mood::Happy
    } else {
        avatar::Mood::Idle
    };
    avatar::Face {
        name: &bot.name,
        icon: &bot.icon,
        color: &bot.color,
        mood,
    }
}

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let header = row()
        .w_full()
        .h(56.0)
        .px(space::L)
        .center_y()
        .gap(space::S)
        .child(
            text("Bots")
                .font(theme.text(size::TITLE, 650.0))
                .color(theme.fg)
                .grow(1.0),
        )
        .child(
            text(s.bots.len().to_string())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.faint),
        );
    let mut list = col().w_full().px(space::S).pb(space::M).gap(space::HAIR);
    for bot in &s.bots {
        list = list.child(entry(s, bot, theme));
    }
    let mut pane = col().h_full().min_h(0.0).fill(theme.panel).child(header);
    if s.bots_error.is_some() || s.lost {
        pane = pane.child(
            row()
                .key("offline")
                .mx(space::S)
                .mb(space::S)
                .px(space::M)
                .h(30.0)
                .radius(radius::M)
                .gap(space::S)
                .center_y()
                .fill(theme.raised)
                .child(kit::dot(theme.danger, 7.0))
                .child(
                    text("Connection lost, retrying")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                ),
        );
    }
    let body = if s.bots.is_empty() {
        kit::centered_note(theme, "No bots yet", "Create one in the mahcode web app.")
    } else {
        theme.kit.scroll_bar(
            col()
                .key("bot-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
    };
    let pane = pane.child(col().w_full().grow(1.0).min_h(0.0).child(body));
    if narrow {
        pane.w_full()
    } else {
        // A hairline on the chat's side.
        pane.w(WIDTH)
            .border_sides([0.0, 1.0, 0.0, 0.0], theme.hairline)
    }
}

fn entry(s: &State, bot: &Bot, theme: &Theme) -> El {
    let selected = s.selected.as_deref() == Some(bot.id.as_str());
    let id = bot.id.clone();
    let mut title = row().w_full().gap(space::S).center_y().child(
        text(bot.name.clone())
            .font(theme.text(size::CARD, if bot.unread { 650.0 } else { 500.0 }))
            .color(theme.fg)
            .truncate()
            .grow(1.0),
    );
    if bot.unread {
        title = title.child(kit::dot(theme.unread, 8.0).label("Unread"));
    }
    let status = if bot.compacting {
        Some(("Compacting", theme.working))
    } else if bot.attention.is_some() {
        Some(("Waiting for you", theme.attention))
    } else if bot.running() {
        Some(("Working", theme.working))
    } else if bot.status == "faulted" {
        Some(("Stopped with an error", theme.danger))
    } else {
        None
    };
    let second = match status {
        Some((label, color)) => Some(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(kit::dot(color, 7.0))
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 500.0))
                        .color(color),
                ),
        ),
        None => {
            let line = if bot.private {
                "Private chat"
            } else {
                bot.description.lines().next().unwrap_or("").trim()
            };
            (!line.is_empty()).then(|| {
                row().w_full().child(
                    text(line.to_owned())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.faint)
                        .truncate()
                        .grow(1.0),
                )
            })
        }
    };
    let mut names = col().grow(1.0).min_w(0.0).gap(space::HAIR).child(title);
    if let Some(second) = second {
        names = names.child(second);
    }
    let mut entry = kit::focusable(row(), theme)
        .key(format!("bot-{}", bot.id))
        .w_full()
        .px(space::S)
        .py(space::S)
        .gap(space::M)
        .radius(radius::L)
        .center_y()
        .role("button")
        .label(bot.name.clone())
        .on_press(move |s: &mut State| s.select(&id))
        .child(avatar::view(face(bot), 40.0, theme))
        .child(names);
    if selected {
        entry = entry.fill(theme.raised);
    } else {
        entry = entry.hover_fill(theme.hover);
    }
    entry
}
