//! One bot's chat: header, the virtualized transcript and the composer.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{El, MaintainVisibleContentPosition, ScrollSpec, Tx, col, row, text};

use super::kit::{self, Tone, avatar, icons, size, space};
use super::{Attention, State, Theme, composer, models, overview, sidebar, time, transcript};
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
        .px(if narrow { space::M } else { space::XL })
}

/// Opens and closes the bot overview.
pub(super) fn panel_toggle(s: &State, theme: &Theme, place: overview::Place) -> El {
    let shown = s.overview.open_in(place);
    let label = if shown {
        "Hide bot overview"
    } else {
        "Show bot overview"
    };
    let button = kit::icon_button(
        theme,
        "overview-toggle",
        &icons::PANEL,
        label,
        move |s: &mut State| {
            let open = !s.overview.open_in(place);
            s.overview.set_open(place, open);
        },
    );
    if shown && place == overview::Place::Beside {
        button.fill(theme.raised)
    } else {
        button
    }
}

fn header(s: &State, bot: &Bot, theme: &Theme, narrow: bool, place: overview::Place) -> El {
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
            .font(theme.text(size::BODY, 600.0))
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
                .font(theme.text(size::SMALL, 400.0))
                .color(color)
                .truncate(),
        );
    }
    let mut line = row().w_full().gap(space::M).center_y();
    if narrow {
        line = line.child(kit::icon_button(
            theme,
            "back",
            &icons::BACK,
            "Back to bots",
            State::deselect,
        ));
    }
    let line = line
        .child(avatar::view(sidebar::face(bot), 32.0, theme))
        .child(names);
    // Aligned with the reading column below it; the empty side balances the button.
    let side = || row().w(40.0).shrink_by(0.0).justify_center();
    let mut bar = row()
        .w_full()
        .h(56.0)
        .items_center()
        .justify_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline);
    if !narrow {
        bar = bar.child(side());
    }
    bar.child(column(narrow).grow(1.0).min_w(0.0).child(line))
        .child(side().child(panel_toggle(s, theme, place)))
}

/// A quiet summary line for a model switch (`MigrationBanner.tsx`).
/// Compaction has no card here — it shows as an `activity_line` at the end of the transcript.
fn working_card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> Option<El> {
    if !bot.summarizing {
        return None;
    }
    let chat = s.chats.get(&bot.session_id);
    let progress = chat.map(|c| &c.summary_progress);
    let elapsed_ms = chat
        .and_then(|c| c.summary_started_at_ms)
        .map(|ms| (chrono::Utc::now().timestamp_millis() - ms).max(0));
    let note = progress.and_then(|p| {
        if p.queued {
            Some(kit::WAITING_FOR_SLOT.to_owned())
        } else {
            p.retry
                .as_ref()
                .map(|r| kit::retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
        }
    });
    let mut words = col().grow(1.0).min_w(0.0).child(
        row()
            .gap(space::XS + 2.0)
            .center_y()
            .child(
                text("Summarizing the chat for the new model")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .truncate(),
            )
            .children(elapsed_ms.map(|ms| {
                text(format!("· {}", kit::format_duration(ms)))
                    .font(theme.text(size::SMALL, 400.0))
                    .font_features([(*b"tnum", 1)])
                    .color(theme.faint)
                    .shrink_by(0.0)
            })),
    );
    if let Some(note) = note {
        words = words.child(
            text(note)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.shades(Tone::Warn).ink)
                .truncate(),
        );
    }
    Some(
        row()
            .key("working-summarizing")
            .w_full()
            .gap(space::S)
            .center_y()
            .pt(space::S)
            .child(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
            .child(words),
    )
}

/// What sits between the transcript and the composer.
fn notices(s: &State, bot: &Bot, theme: &Theme, narrow: bool, reduced_motion: bool) -> Option<El> {
    let chat = s.chats.get(&bot.session_id);
    let mut cards: Vec<El> = Vec::new();
    cards.extend(working_card(s, bot, theme, reduced_motion));
    let answer_elsewhere = "Answer it in the mahcode web app for now.";
    match chat.and_then(|c| c.attention.as_ref()) {
        Some(Attention::Question {
            question, options, ..
        }) => cards.push(kit::ask_card(
            theme,
            "Question",
            question,
            options,
            answer_elsewhere,
        )),
        Some(Attention::Permission { tool, target, .. }) => cards.push(kit::ask_card(
            theme,
            "Permission",
            &format!("{tool} {target}"),
            &[],
            answer_elsewhere,
        )),
        None if bot.attention.is_some() => cards.push(kit::ask_card(
            theme,
            "Waiting for you",
            &format!("{} asked something.", bot.name),
            &[],
            answer_elsewhere,
        )),
        None => {}
    }
    if let Some(switch) = chat.and_then(|c| c.switch.as_ref()) {
        cards.push(models::switch_card(switch, theme));
    }
    let mut strips: Vec<El> = Vec::new();
    if let Some(retrying) = chat.and_then(|c| c.retrying.as_deref()) {
        strips.push(kit::banner(theme, "retrying", Tone::Warn, retrying));
    }
    if let Some(failure) = chat.and_then(|c| c.failure.as_deref()) {
        strips.push(kit::banner(theme, "failure", Tone::Danger, failure));
    }
    if s.lost || s.bots_error.is_some() {
        strips.push(kit::banner(
            theme,
            "offline",
            Tone::Warn,
            "Offline, reconnecting. What you see may be behind.",
        ));
    }
    if cards.is_empty() && strips.is_empty() {
        return None;
    }
    let mut stack = column(narrow).gap(space::S).children(cards);
    for strip in strips {
        stack = stack.child(row().w_full().justify_center().child(strip));
    }
    Some(
        row()
            .key("notices")
            .w_full()
            .justify_center()
            .pb(space::S)
            .child(stack),
    )
}

pub fn view(
    s: &State,
    bot: &Bot,
    theme: &Rc<Theme>,
    narrow: bool,
    place: overview::Place,
    reduced_motion: bool,
) -> El {
    let mut transcript = col()
        .key("chat-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(body(
            s,
            Target {
                session_id: &bot.session_id,
                private: bot.private,
                name: &bot.name,
            },
            theme,
            narrow,
            reduced_motion,
        ));
    if s.chats
        .get(&bot.session_id)
        .is_some_and(|c| !c.at_bottom && c.unseen)
    {
        transcript = transcript.child(
            row()
                .key("jump-row")
                // Floats over the transcript's last lines.
                .pin(Some(0.0), None, Some(0.0), Some(space::S))
                .justify_center()
                .child(kit::jump_button(
                    theme,
                    "New messages",
                    |s: &mut State, tx: &mut Tx| s.follow(tx),
                )),
        );
    }
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header(s, bot, theme, narrow, place).key("chat-head"))
        .child(transcript)
        .children(notices(s, bot, theme, narrow, reduced_motion))
        .child(composer::view(s, bot, theme, narrow).key("composer"))
}

/// Whose transcript the body shows: a bot's chat or one of its sessions.
pub(super) struct Target<'a> {
    pub session_id: &'a str,
    pub private: bool,
    /// Named where there is nothing to read yet.
    pub name: &'a str,
}

pub(super) fn body(
    s: &State,
    target: Target<'_>,
    theme: &Rc<Theme>,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    if target.private {
        return kit::centered_note(
            theme,
            "This chat is private",
            "It belongs to the person the bot is for.",
        );
    }
    let Some(chat) = s.chats.get(target.session_id) else {
        return kit::centered_note(theme, "Loading…", "");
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
                .child(kit::button(
                    theme,
                    "retry-chat",
                    "Try again",
                    State::reload_chat,
                )),
            None => kit::centered_note(theme, "Loading…", ""),
        };
    }
    if chat.rows.is_empty() {
        return kit::centered_note(
            theme,
            "No messages yet",
            &format!("Whatever you and {} say shows up here.", target.name),
        );
    }

    let session = target.session_id.to_owned();
    let (key_session, row_session) = (session.clone(), session.clone());
    let (older_session, end_session) = (session.clone(), session.clone());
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
                Some(r) => transcript::view(s, r, &row_theme, narrow, today),
                None => col(),
            },
        )
        .virtual_rows_version(chat.revision)
        .on_visible_rows(move |s: &mut State, range| {
            range.start < PREFETCH_ROWS && s.load_older_of(&older_session)
        });

    let older = if chat.error.is_some() {
        Some(kit::button(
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
    // The last message stays clear of the composer.
    let mut content = col().w_full().pt(space::M).pb(space::XL);
    if let Some(older) = older {
        content = content.child(row().w_full().pb(8.0).justify_center().child(older));
    }
    let bot = s.bots.iter().find(|b| b.session_id == target.session_id);
    let has_working_row = chat.rows.iter().any(|r| {
        matches!(
            r.kind,
            crate::model::rows::RowKind::Turn {
                status: crate::model::rows::TurnStatus::Running,
                ..
            }
        )
    });
    let show_compacting_line =
        bot.is_some_and(|b| b.compacting && !b.summarizing) && !has_working_row;
    let activity = show_compacting_line.then(|| {
        let elapsed_ms = chat
            .summary_started_at_ms
            .map(|ms| (chrono::Utc::now().timestamp_millis() - ms).max(0));
        let open_sid = session.clone();
        row()
            .w_full()
            .justify_center()
            .child(column(narrow).child(kit::activity_line(
                theme,
                kit::ActivityLine {
                    key: "activity-compaction",
                    label: "Compacting context",
                    detail: None,
                    elapsed_ms,
                    tokens: None,
                    active: true,
                    reduced_motion,
                    aria_label: Some("Inspect live compaction"),
                    touch: narrow,
                },
                Some(move |s: &mut State| {
                    s.open_compaction_live_from(&open_sid, Some("activity-compaction"))
                }),
            )))
    });
    let viewport = col()
        // Keyed by chat: switching bots mounts a new viewport, which opens at its bottom.
        .key(format!("chat-{session}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(48.0))
        .on_at_bottom(move |s: &mut State, at_bottom| s.at_bottom(&end_session, at_bottom))
        .child(content.child(rows).children(activity));
    theme.kit.scroll_bar(viewport)
}
