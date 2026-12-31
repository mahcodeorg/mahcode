//! One bot's chat: header, the virtualized transcript and the composer.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{El, MaintainVisibleContentPosition, ScrollSpec, Tx, col, row, text};

use super::kit::{self, Tone, size, space};
use super::{
    State, Theme, composer, frame, models, overview, prompts, time, transcript, waiting_banner,
};
use crate::model::types::Bot;

/// The widest the reading column gets.
pub const COLUMN: f32 = 780.0;
/// A reader this close to the end is at it (the web app's `useTranscriptScroll`).
const FOLLOW_ZONE: f32 = 16.0;
/// How close to the oldest loaded row the view gets before the next page is asked for.
const PREFETCH_ROWS: usize = 8;
/// The room under the last row. It is always there, and the activity line is drawn inside it, so
/// nothing moves when "Working" comes or goes.
pub(super) const TAIL: f32 = 46.0;

/// The centred reading column shared by the transcript and the composer.
pub fn column(narrow: bool) -> El {
    col()
        .w_full()
        .max_w(COLUMN)
        .px(if narrow { space::M } else { space::XL })
}

/// A quiet summary line for a model switch (`MigrationBanner.tsx`).
/// Compaction has no card here — it shows as an `activity_line` at the end of the transcript.
fn working_card(
    s: &State,
    session_id: &str,
    summarizing: bool,
    theme: &Theme,
    reduced_motion: bool,
) -> Option<El> {
    if !summarizing {
        return None;
    }
    let chat = s.chats.get(session_id);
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

pub(super) struct NoticeTarget<'a> {
    pub session_id: &'a str,
    pub name: &'a str,
    pub summarizing: bool,
    pub has_attention: bool,
}

/// What sits between the transcript and the composer.
pub(super) fn session_notices(
    s: &State,
    target: NoticeTarget<'_>,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    let chat = s.chats.get(target.session_id);
    let mut cards: Vec<El> = Vec::new();
    cards.extend(working_card(
        s,
        target.session_id,
        target.summarizing,
        theme,
        reduced_motion,
    ));
    cards.extend(prompts::cards(s, target.session_id, theme, narrow));
    if chat.map_or(target.has_attention, |c| {
        c.question.is_none()
            && c.permissions.is_empty()
            && c.fallback_attention(target.has_attention)
    }) {
        cards.push(kit::ask_card(
            theme,
            "Waiting for you",
            &format!("{} asked something.", target.name),
            &[],
            "Waiting for the prompt details from the server.",
        ));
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

pub(super) fn jump_to_bottom(s: &State, session_id: &str, theme: &Theme) -> Option<El> {
    s.chats
        .get(session_id)
        .is_some_and(|c| !c.at_bottom && c.unseen)
        .then(|| {
            row()
                .key("jump-row")
                // Floats over the transcript's last lines.
                .pin(Some(0.0), None, Some(0.0), Some(space::S))
                .justify_center()
                .child(kit::jump_button(
                    theme,
                    "New messages",
                    |s: &mut State, tx: &mut Tx| s.follow(tx),
                ))
        })
}

/// On a phone, what a swipe to the right may start on; elsewhere the element as it is.
pub(super) fn swipe_zone(narrow: bool, el: El) -> El {
    if narrow {
        frame::drawer::swipe_zone(el)
    } else {
        el
    }
}

pub(super) fn drop_target(el: El) -> El {
    el.accepts_drag(|s: &State, _| s.can_attach())
        .drop_feedback(|_: &State, _| rune::DropFeedback::copy())
        .on_drop_hover(|s: &mut State, over, _| s.composer_dragging = over)
        .on_drop_files(|s: &mut State, paths, _| s.attach_paths(paths))
}

pub fn view(
    s: &State,
    bot: &Bot,
    theme: &Rc<Theme>,
    narrow: bool,
    place: overview::Place,
    reduced_motion: bool,
) -> El {
    let transcript = swipe_zone(
        narrow,
        col()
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
            ))
            .children(jump_to_bottom(s, &bot.session_id, theme)),
    );
    // Only the chat below its header keeps clear of the floating overview card.
    let inset = s.overview.inset(place);
    let under = col()
        .key("chat-under")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pr(inset)
        .child(transcript)
        .children(session_notices(
            s,
            NoticeTarget {
                session_id: &bot.session_id,
                name: &bot.name,
                summarizing: bot.summarizing,
                has_attention: bot.attention.is_some(),
            },
            theme,
            narrow,
            reduced_motion,
        ))
        .children(waiting_banner::view(
            s,
            &bot.session_id,
            theme,
            narrow,
            reduced_motion,
        ))
        .child(composer::view(s, composer::Target::from_bot(bot), theme, narrow).key("composer"));
    drop_target(
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .fill(rune::Color::TRANSPARENT),
    )
    // A wide window has its tabs and no bar of its own, as in the web.
    .children(narrow.then(|| {
        swipe_zone(
            true,
            frame::chat_bar::bot(s, bot, theme, place).key("chat-head"),
        )
    }))
    .child(under)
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
    transcript_list(
        s,
        chat,
        target.session_id,
        target.name,
        None,
        theme,
        narrow,
        reduced_motion,
    )
}

/// Read-only transcript body for the child-session / attached-session overlay.
pub fn overlay_body(
    s: &State,
    session_id: &str,
    theme: &Rc<Theme>,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let Some(overlay) = s
        .child_overlay
        .as_ref()
        .filter(|o| o.session_id == session_id)
    else {
        return kit::centered_note(theme, "Loading…", "");
    };
    if !overlay.chat.loaded && overlay.chat.transcript.messages.is_empty() {
        if overlay.load_error.is_some() {
            return col().w_full().grow(1.0);
        }
        return kit::centered_note(theme, "Loading…", "");
    }
    let depth = s.child_stack.len().saturating_sub(1);
    transcript_list(
        s,
        &overlay.chat,
        session_id,
        "child",
        Some(depth),
        theme,
        narrow,
        reduced_motion,
    )
}

#[allow(clippy::too_many_arguments)]
fn transcript_list(
    s: &State,
    chat: &super::Chat,
    target_session_id: &str,
    target_name: &str,
    overlay_depth: Option<usize>,
    theme: &Rc<Theme>,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let in_overlay = overlay_depth.is_some();
    if !chat.loaded && !in_overlay {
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
                        .max_w(440.0)
                        .selectable(true)
                        .selection_color(theme.selection),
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
        return if in_overlay {
            kit::centered_note(theme, "No activity yet.", "")
        } else {
            kit::centered_note(
                theme,
                "No messages yet",
                &format!("Whatever you and {} say shows up here.", target_name),
            )
        };
    }

    let session = target_session_id.to_owned();
    let (key_session, row_session) = (session.clone(), session.clone());
    let older_session = session.clone();
    let (end_session, scroll_session, settle_session) =
        (session.clone(), session.clone(), session.clone());
    let row_theme = theme.clone();
    let today = time::today();
    let rows_key = if in_overlay {
        format!("overlay-rows-{session}")
    } else {
        "rows".to_owned()
    };
    let rows = col()
        .key(rows_key)
        .w_full()
        .selection_group(true)
        .virtual_rows(
            chat.rows.len(),
            64.0,
            move |s: &State, i| {
                let Some(chat) = s.transcript_chat(&key_session, in_overlay) else {
                    return Cow::Borrowed("");
                };
                let Some(row) = chat.rows.get(i) else {
                    return Cow::Borrowed("");
                };
                if let crate::model::rows::RowKind::Tool { call, .. } = &row.kind
                    && chat.resolved_subagents.get(&call.id).is_some_and(|sub| {
                        sub.status == crate::model::subagent::ChildStatus::Running
                            && sub.started_at_ms.is_some()
                    })
                {
                    return Cow::Owned(format!("{}@{}", row.key, s.clock_tick));
                }
                Cow::Borrowed(row.key.as_str())
            },
            move |s: &State, i| match s
                .transcript_chat(&row_session, in_overlay)
                .and_then(|c| c.rows.get(i))
            {
                Some(r) => transcript::view_in(
                    s,
                    &row_session,
                    overlay_depth,
                    r,
                    &row_theme,
                    narrow,
                    today,
                    reduced_motion,
                ),
                None => col(),
            },
        )
        .virtual_rows_version(chat.revision)
        .on_visible_rows(move |s: &mut State, range| {
            if in_overlay {
                if let Some(o) = s
                    .child_overlay
                    .as_mut()
                    .filter(|o| o.session_id == older_session)
                {
                    o.chat.visible_rows = Some(range.clone());
                }
                return range.start < PREFETCH_ROWS && s.load_child_older(&older_session);
            }
            if let Some(chat) = s.chats.get_mut(&older_session) {
                chat.visible_rows = Some(range.clone());
            }
            transcript::rail::sync_visible_rows(s, &older_session, &range);
            range.start < PREFETCH_ROWS && s.load_older_of(&older_session)
        });

    let older = if in_overlay && chat.error.is_some() {
        let id = session.clone();
        Some(kit::button(
            theme,
            "retry-child-older",
            "Could not load older messages. Retry",
            move |s: &mut State| {
                if let Some(overlay) = s.child_overlay.as_mut().filter(|o| o.session_id == id) {
                    overlay.chat.error = None;
                }
                s.load_child_older(&id);
            },
        ))
    } else if in_overlay {
        None
    } else if chat.error.is_some() {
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
    let mut content = col().w_full().pt(space::M);
    if let Some(older) = older {
        content = content.child(row().w_full().pb(8.0).justify_center().child(older));
    }
    let bot = (!in_overlay)
        .then(|| s.bots.iter().find(|b| b.session_id == target_session_id))
        .flatten();
    let activity = super::activity::view(
        s,
        chat,
        bot,
        &session,
        theme,
        narrow,
        reduced_motion,
        in_overlay,
    );
    let chat_key = if in_overlay {
        format!("overlay-chat-{session}")
    } else {
        format!("chat-{session}")
    };
    let tail_key = if in_overlay {
        format!("overlay-tail-{session}")
    } else {
        "tail".to_owned()
    };
    let wrap_key = if in_overlay {
        format!("overlay-chat-scroll-wrap-{session}")
    } else {
        "chat-scroll-wrap".to_owned()
    };
    let viewport = col()
        // Keyed by chat: switching bots mounts a new viewport, which opens at its bottom.
        .key(chat_key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(
            FOLLOW_ZONE,
        ))
        .on_at_bottom(move |s: &mut State, at_bottom| {
            if !in_overlay {
                s.at_bottom(&end_session, at_bottom);
            }
        })
        .on_scroll_offset_state(move |s: &mut State, pos, tx| {
            if !in_overlay {
                s.reader_scrolled(&scroll_session, pos, tx);
                transcript::rail::on_scroll_offset(s, &scroll_session, pos, tx);
            }
        })
        .on_scroll_end_state(move |s: &mut State, pos, tx| {
            if !in_overlay {
                transcript::rail::on_scroll_end(s, &settle_session, pos, tx);
            }
        })
        // The tail also keeps the last message clear of the composer.
        .child(
            content
                .child(rows)
                // Keyed: the "Beginning of the chat" line before it comes and goes.
                .child(col().key(tail_key).w_full().min_h(TAIL).children(activity)),
        );
    let scrolled = theme.kit.scroll_bar(viewport);
    let mut wrap = col()
        .key(wrap_key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(scrolled);
    if !in_overlay {
        wrap = wrap.children(transcript::rail::view(
            s,
            &session,
            theme,
            narrow,
            reduced_motion,
        ));
    }
    wrap
}
