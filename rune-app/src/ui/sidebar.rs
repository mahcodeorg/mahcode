//! The bots list.

use rune::{Cursor, El, ScrollSpec, col, row, text};

use super::{State, Theme, avatar, widgets};
use crate::model::types::Bot;

pub const WIDTH: f32 = 304.0;

pub fn view(s: &State, theme: &Theme, narrow: bool) -> El {
    let header = row()
        .w_full()
        .h(56.0)
        .px(18.0)
        .center_y()
        .gap(8.0)
        .child(
            text("Bots")
                .font(theme.text(17.0, 650.0))
                .color(theme.fg)
                .grow(1.0),
        )
        .child(
            text(s.bots.len().to_string())
                .font(theme.text(12.0, 500.0))
                .color(theme.faint),
        );
    let mut list = col().w_full().px(8.0).pb(12.0).gap(2.0);
    for bot in &s.bots {
        list = list.child(entry(s, bot, theme));
    }
    let mut pane = col().h_full().min_h(0.0).fill(theme.panel).child(header);
    if s.bots_error.is_some() {
        pane = pane.child(
            row()
                .key("offline")
                .mx(8.0)
                .mb(6.0)
                .px(10.0)
                .h(30.0)
                .radius(8.0)
                .gap(8.0)
                .center_y()
                .fill(theme.raised)
                .child(widgets::dot(theme.danger, 7.0))
                .child(
                    text("Connection lost, retrying")
                        .font(theme.text(12.0, 500.0))
                        .color(theme.muted),
                ),
        );
    }
    let body = if s.bots.is_empty() {
        widgets::centered_note(theme, "No bots yet", "Create one in the mahcode web app.")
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
    let mut title = row().w_full().gap(8.0).center_y().child(
        text(bot.name.clone())
            .font(theme.text(14.0, if bot.unread { 650.0 } else { 500.0 }))
            .color(theme.fg)
            .truncate()
            .grow(1.0),
    );
    if bot.unread {
        title = title.child(widgets::dot(theme.unread, 8.0).label("Unread"));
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
                .gap(6.0)
                .center_y()
                .child(widgets::dot(color, 7.0))
                .child(
                    text(label)
                        .font(theme.text(12.5, 500.0))
                        .color(color)
                        .truncate(),
                ),
        ),
        None => {
            let line = bot.description.lines().next().unwrap_or("").trim();
            let line = if bot.private { "Private chat" } else { line };
            (!line.is_empty()).then(|| {
                row().w_full().child(
                    text(line.to_owned())
                        .font(theme.text(12.5, 400.0))
                        .color(theme.faint)
                        .truncate()
                        .grow(1.0),
                )
            })
        }
    };
    let entry = row()
        .key(format!("bot-{}", bot.id))
        .w_full()
        .h(58.0)
        .px(10.0)
        .gap(12.0)
        .radius(10.0)
        .center_y()
        .role("button")
        .label(bot.name.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| s.select(&id))
        .child(avatar::view(bot, 38.0, theme))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(title)
                .children(second),
        );
    if selected {
        entry.fill(theme.raised)
    } else {
        entry.hover_fill(theme.hover)
    }
}
