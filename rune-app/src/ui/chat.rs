//! One bot's chat: header, the virtualized transcript and the composer.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Cursor, El, MaintainVisibleContentPosition, ScrollSpec, col, icon, row, text};

use super::{State, Theme, avatar, composer, row as transcript_row, time, widgets};
use crate::model::types::Bot;

/// The widest the reading column gets.
pub const COLUMN: f32 = 780.0;
/// How close to the oldest loaded row the view gets before the next page is asked for.
const PREFETCH_ROWS: usize = 8;

/// The centred reading column shared by the transcript and the composer.
pub fn column(narrow: bool) -> El {
    col()
        .w_full()
        .max_w(COLUMN)
        .px(if narrow { 12.0 } else { 24.0 })
}

fn header(bot: &Bot, theme: &Theme, narrow: bool) -> El {
    let subtitle = if bot.running() {
        "Working".to_owned()
    } else {
        bot.description
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let mut names = col().grow(1.0).min_w(0.0).child(
        text(bot.name.clone())
            .font(theme.text(14.5, 600.0))
            .color(theme.fg)
            .truncate(),
    );
    if !subtitle.is_empty() {
        let color = if bot.running() {
            theme.working
        } else {
            theme.faint
        };
        names = names.child(
            text(subtitle)
                .font(theme.text(12.0, 400.0))
                .color(color)
                .truncate(),
        );
    }
    let mut line = row().w_full().gap(10.0).center_y();
    if narrow {
        line = line.child(
            row()
                .key("back")
                .size(36.0, 36.0)
                .radius(8.0)
                .center()
                .role("button")
                .label("Back to bots")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .hover_fill(theme.raised)
                .on_press(State::deselect)
                .child(icon(&widgets::BACK, 18.0).color(theme.fg)),
        );
    }
    let line = line.child(avatar::view(bot, 32.0, theme)).child(names);
    // Aligned with the reading column below it.
    row()
        .w_full()
        .h(56.0)
        .items_center()
        .justify_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(column(narrow).child(line))
}

pub fn view(s: &State, bot: &Bot, theme: &Rc<Theme>, narrow: bool) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header(bot, theme, narrow))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(body(s, bot, theme, narrow)),
        )
        .child(composer::view(s, bot, theme, narrow))
}

fn body(s: &State, bot: &Bot, theme: &Rc<Theme>, narrow: bool) -> El {
    if bot.private {
        return widgets::centered_note(
            theme,
            "This chat is private",
            "It belongs to the person the bot is for.",
        );
    }
    let Some(chat) = s.chats.get(&bot.session_id) else {
        return widgets::centered_note(theme, "Loading…", "");
    };
    if !chat.loaded {
        return match &chat.error {
            Some(error) => col()
                .w_full()
                .h_full()
                .center()
                .gap(10.0)
                .padding(24.0)
                .child(
                    text("Could not load this chat")
                        .font(theme.text(15.0, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text(error.clone())
                        .font(theme.text(12.0, 400.0))
                        .color(theme.faint)
                        .wrap()
                        .max_w(440.0),
                )
                .child(widgets::button(theme, "retry-chat", "Try again", |s| {
                    if let Some(id) = s.selected.clone() {
                        s.select(&id);
                    }
                })),
            None => widgets::centered_note(theme, "Loading…", ""),
        };
    }
    if chat.rows.is_empty() {
        return widgets::centered_note(
            theme,
            "No messages yet",
            &format!("Whatever you and {} say shows up here.", bot.name),
        );
    }

    let session = bot.session_id.clone();
    let (key_session, row_session) = (session.clone(), session.clone());
    let row_theme = theme.clone();
    let today = time::today();
    let rows = col()
        .key("rows")
        .w_full()
        .virtual_rows(
            chat.rows.len(),
            64.0,
            move |s: &State, i| {
                let row = s.chats.get(&key_session).and_then(|c| c.rows.get(i));
                Cow::Borrowed(row.map_or("", |r| r.key.as_str()))
            },
            move |s: &State, i| match s.chats.get(&row_session).and_then(|c| c.rows.get(i)) {
                Some(r) => transcript_row::view(s, r, &row_theme, narrow, today),
                None => col(),
            },
        )
        .virtual_rows_version(chat.revision)
        .on_visible_rows(|s: &mut State, range| range.start < PREFETCH_ROWS && s.load_older());

    let older = if chat.error.is_some() {
        Some(widgets::button(
            theme,
            "retry-older",
            "Could not load older messages. Retry",
            State::retry_older,
        ))
    } else if chat.transcript.has_more {
        None
    } else {
        Some(
            text("Beginning of the chat")
                .font(theme.text(11.5, 400.0))
                .color(theme.faint),
        )
    };
    let mut content = col().w_full().pt(12.0).pb(16.0);
    if let Some(older) = older {
        content = content.child(row().w_full().pb(8.0).justify_center().child(older));
    }
    let viewport = col()
        // Keyed by chat: switching bots mounts a new viewport, which opens at its bottom.
        .key(format!("chat-{session}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(48.0))
        .child(content.child(rows));
    theme.kit.scroll_bar(viewport)
}
