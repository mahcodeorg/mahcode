//! One bot's chat: header, the virtualized transcript and the composer.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{El, MaintainVisibleContentPosition, ScrollSpec, Tx, col, row, text};

use super::kit::{self, Tone, avatar, icons, radius, size, space};
use super::{
    State, Theme, composer, frame, models, overview, sidebar, telemetry, time, transcript,
    waiting_banner,
};
use crate::model::overview::quota::{self, Level as QuotaLevel};
use crate::model::sidebar::model_info::format_tokens;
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

/// Opens and closes the bot overview (the web app's `SessionOverview` button, in the chat's own
/// header: the window's header bar leaves its right side for the review panel).
pub(super) fn panel_toggle(s: &State, theme: &Theme, place: overview::Place, busy: bool) -> El {
    let shown = s.overview.open_in(place);
    let label = if shown {
        "Hide bot overview"
    } else {
        "Show bot overview"
    };
    let button = kit::icon_button(
        theme,
        "overview-toggle",
        &icons::LAYOUT_LIST,
        label,
        move |s: &mut State| {
            let open = !s.overview.open_in(place);
            s.set_overview_open(place, open);
        },
    );
    let button = if shown && place == overview::Place::Beside {
        button.fill(theme.raised)
    } else {
        button
    };
    if busy {
        button.child(frame::chat_bar::busy_dot(theme).pin(Some(13.0), Some(4.0), None, None))
    } else {
        button
    }
}

/// Compact label-over-value cell for the desktop header stats micro-grid.
fn stat_cell(theme: &Theme, key: &str, label: &str, value: String, color: rune::Color) -> El {
    col()
        .key(key)
        .shrink_by(0.0)
        .items_end()
        .gap(1.0)
        .child(
            text(label.to_owned())
                .font(theme.text(size::MICRO, 600.0))
                .color(theme.faint),
        )
        .child(
            text(value)
                .font(theme.text(size::SMALL, 600.0))
                .font_features([(*b"tnum", 1)])
                .color(color),
        )
}

/// Compact inline context/quota stats shown in the desktop chat header when the overview panel is
/// not docked beside the chat.
fn header_stats(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    let data = telemetry::data(s, &bot.session_id);
    let ctx = data
        .view
        .percent()
        .map(|p| {
            (
                format!("{p}%"),
                telemetry::level_color(theme, data.view.level, theme.muted),
            )
        })
        .or_else(|| {
            data.view
                .used
                .map(|used| (format_tokens(used), theme.muted))
        });

    let quota = bot.selected_model.as_deref().and_then(|model| {
        let want = overview::quota_want_for_model(model, false)?;
        let figures = s.overview.store.quota(&want).data?;
        if !figures.available {
            return None;
        }
        let now = chrono::Utc::now();
        let row = figures
            .groups
            .iter()
            .flat_map(|g| &g.buckets)
            .map(|b| quota::row(b, now))
            .max_by(|a, b| a.fraction.total_cmp(&b.fraction))?;
        let pct = (row.fraction * 100.0).round() as u32;
        let color = match row.level {
            QuotaLevel::Good => theme.muted,
            QuotaLevel::Warn => theme.shades(Tone::Warn).ink,
            QuotaLevel::Low => theme.danger,
        };
        Some((format!("{pct}%"), color))
    });

    if ctx.is_none() && quota.is_none() {
        return None;
    }

    let mut label_parts = Vec::new();
    let mut grid = row().shrink_by(0.0).gap(space::M).center_y();
    if let Some((val, color)) = ctx {
        label_parts.push(format!("Context {val}"));
        grid = grid.child(stat_cell(theme, "header-stat-ctx", "CTX", val, color));
    }
    if let Some((val, color)) = quota {
        label_parts.push(format!("Quota {val} used"));
        grid = grid.child(stat_cell(theme, "header-stat-quota", "QUOTA", val, color));
    }

    let mut button = kit::focusable(grid, theme)
        .key("chat-header-stats")
        .h(38.0)
        .px(space::S)
        .radius(radius::S)
        .role("button")
        .label(format!("Session telemetry: {}", label_parts.join(", ")))
        .help("Session telemetry")
        .hover_fill(theme.raised)
        .on_press(|s: &mut State| s.toggle_telemetry());
    if s.telemetry.is_open() {
        button = button.fill(theme.raised);
    }
    Some(button)
}

/// A wide window's chat bar; a phone has its own bar, with the menu button.
fn header(s: &State, bot: &Bot, theme: &Theme, narrow: bool, place: overview::Place) -> El {
    if narrow {
        return frame::chat_bar::bot(s, bot, theme, place);
    }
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
    let av = avatar::view(sidebar::face(bot), 32.0, theme);
    let av = if bot.compacting || bot.summarizing {
        avatar::ring(
            theme,
            avatar::Ring::Compacting,
            "chat-avatar-ring",
            (32.0_f32 * 0.28).round(),
            av,
        )
    } else {
        av
    };
    let av = row().key("chat-header-avatar").shrink_by(0.0).child(av);
    let inset = s.overview.inset(place);
    let toggle = panel_toggle(
        s,
        theme,
        place,
        bot.running() || bot.compacting || bot.summarizing,
    );
    let bar = row()
        .w_full()
        .h(56.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline);
    if inset > 0.0 {
        // Overview is docked beside the chat: keep the title column aligned with `chat-under`
        // (same `inset` on the right) and place the overview toggle above the docked card.
        let line = row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(av)
            .child(names);
        bar.child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_center()
                .child(column(false).child(line)),
        )
        .child(
            row()
                .w(inset)
                .h(56.0)
                .shrink_by(0.0)
                .pr(space::M)
                .justify_end()
                .center_y()
                .child(toggle),
        )
    } else {
        // No docked overview beside the chat: show compact stats next to the toggle inside the
        // same reading column so the avatar stays flush with the transcript left edge and the
        // controls never overlap the bot name at narrower desktop widths.
        let stats = header_stats(s, bot, theme);
        let mut line = row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(av)
            .child(names);
        if let Some(stats) = stats {
            line = line.child(stats).child(
                rune::el()
                    .size(1.0, 22.0)
                    .shrink_by(0.0)
                    .fill(theme.hairline),
            );
        }
        bar.justify_center()
            .child(column(false).child(line.child(toggle)))
    }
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
    let answer_elsewhere = "Answer it in the mahcode web app for now.";
    if let Some(c) = chat {
        for perm in &c.permissions {
            cards.push(kit::ask_card(
                theme,
                "Permission",
                &format!("{} {}", perm.tool_name, perm.canonical_target),
                &[],
                answer_elsewhere,
            ));
        }
        if let Some(q) = &c.question {
            let labels: Vec<String> = q.options.iter().map(|o| o.label.clone()).collect();
            cards.push(kit::ask_card(
                theme,
                "Question",
                &q.question,
                &labels,
                answer_elsewhere,
            ));
        }
    }
    if chat.is_none_or(|c| c.question.is_none() && c.permissions.is_empty())
        && target.has_attention
    {
        cards.push(kit::ask_card(
            theme,
            "Waiting for you",
            &format!("{} asked something.", target.name),
            &[],
            answer_elsewhere,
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
    .child(swipe_zone(
        narrow,
        header(s, bot, theme, narrow, place).key("chat-head"),
    ))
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
        return kit::centered_note(
            theme,
            "No messages yet",
            &format!("Whatever you and {} say shows up here.", target.name),
        );
    }

    let session = target.session_id.to_owned();
    let (key_session, row_session) = (session.clone(), session.clone());
    let (older_session, end_session) = (session.clone(), session.clone());
    let (scroll_session, settle_session) = (session.clone(), session.clone());
    let row_theme = theme.clone();
    let today = time::today();
    let rows = col()
        .key("rows")
        .w_full()
        .selection_group(true)
        .virtual_rows(
            chat.rows.len(),
            64.0,
            move |s: &State, i| {
                let row = s.chats.get(&key_session).and_then(|c| c.rows.get(i));
                Cow::Borrowed(row.map_or("", |r| r.key.as_str()))
            },
            move |s: &State, i| match s.chats.get(&row_session).and_then(|c| c.rows.get(i)) {
                Some(r) => transcript::view(s, r, &row_theme, narrow, today, reduced_motion),
                None => col(),
            },
        )
        .virtual_rows_version(chat.revision)
        .on_visible_rows(move |s: &mut State, range| {
            if let Some(chat) = s.chats.get_mut(&older_session) {
                chat.visible_rows = Some(range.clone());
            }
            transcript::rail::sync_visible_rows(s, &older_session, &range);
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
    let mut content = col().w_full().pt(space::M);
    if let Some(older) = older {
        content = content.child(row().w_full().pb(8.0).justify_center().child(older));
    }
    let bot = s.bots.iter().find(|b| b.session_id == target.session_id);
    let activity = super::activity::view(chat, bot, &session, theme, narrow, reduced_motion);
    let viewport = col()
        // Keyed by chat: switching bots mounts a new viewport, which opens at its bottom.
        .key(format!("chat-{session}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(
            FOLLOW_ZONE,
        ))
        .on_at_bottom(move |s: &mut State, at_bottom| s.at_bottom(&end_session, at_bottom))
        .on_scroll_offset_state(move |s: &mut State, pos, tx| {
            s.reader_scrolled(&scroll_session, pos, tx);
            transcript::rail::on_scroll_offset(s, &scroll_session, pos, tx);
        })
        .on_scroll_end_state(move |s: &mut State, pos, tx| {
            transcript::rail::on_scroll_end(s, &settle_session, pos, tx);
        })
        // The tail also keeps the last message clear of the composer.
        .child(
            content
                .child(rows)
                // Keyed: the "Beginning of the chat" line before it comes and goes.
                .child(col().key("tail").w_full().min_h(TAIL).children(activity)),
        );
    let scrolled = theme.kit.scroll_bar(viewport);
    col()
        .key("chat-scroll-wrap")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(scrolled)
        .children(transcript::rail::view(
            s,
            &session,
            theme,
            narrow,
            reduced_motion,
        ))
}
