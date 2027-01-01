//! One transcript row: which view a row kind gets.

pub mod bubble;
mod cards;
pub mod diff;
pub mod entrance;
pub mod pictures;
mod process_chip;
pub mod rail;
pub mod subagent_row;
mod thinking;
mod tool;
mod tool_group;

use chrono::NaiveDate;
use rune::{El, Tx, col, row, text};

use super::kit::{self, Prose, Theme, Tone, radius, size, space};
use super::{State, chat, copy, time};
use crate::model::rows::{Delivery, Gap, Row, RowKind, TurnStatus};

fn above(gap: Gap) -> f32 {
    match gap {
        Gap::Turn => space::XXL,
        Gap::Block => space::L,
        Gap::Tight => space::XS,
    }
}

pub fn view(
    s: &State,
    r: &Row,
    theme: &Theme,
    narrow: bool,
    today: NaiveDate,
    reduced_motion: bool,
) -> El {
    let session_id = s.chat_id().unwrap_or_default();
    view_in(
        s,
        &session_id,
        None,
        r,
        theme,
        narrow,
        today,
        reduced_motion,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn view_in(
    s: &State,
    session_id: &str,
    overlay_depth: Option<usize>,
    r: &Row,
    theme: &Theme,
    narrow: bool,
    today: NaiveDate,
    reduced_motion: bool,
) -> El {
    // Running turns report their phase in the single `activity_line` at the bottom and must
    // take zero vertical space (no gap above an empty box).
    if matches!(
        r.kind,
        RowKind::Turn {
            status: TurnStatus::Running,
            ..
        }
    ) {
        return col().w_full().h(0.0);
    }
    let scoped_key;
    let key = if overlay_depth.is_some() {
        scoped_key = format!("child-{session_id}-{}", r.key);
        scoped_key.as_str()
    } else {
        r.key.as_str()
    };
    let open = s.expanded.contains(key);
    let body = match &r.kind {
        RowKind::Day(stamp) => day(theme, &time::day_label(stamp, today)),
        RowKind::User {
            text,
            at,
            telegram,
            delivery,
        } => {
            let bot = overlay_depth.is_none().then(|| s.bot()).flatten();
            let compacting = bot.is_some_and(|b| b.compacting && !b.summarizing);
            let summarizing = bot.map_or_else(
                || {
                    s.overview
                        .store
                        .session(session_id)
                        .is_some_and(|x| x.summarizing)
                },
                |b| b.summarizing,
            );
            let since_ms = compacting
                .then(|| s.chat().and_then(|c| c.summary_started_at_ms))
                .flatten();
            user(
                s,
                session_id,
                theme,
                key,
                text,
                at,
                *telegram,
                delivery.as_ref(),
                (compacting, summarizing, since_ms, reduced_motion),
                narrow,
            )
        }
        RowKind::Worker(report, at) => cards::worker(s, theme, key, report, at, open),
        RowKind::Ping { name, body, at } => cards::ping(s, theme, key, name, body, at, open),
        RowKind::Mailbox(mail, at) => cards::mailbox(theme, key, mail, at, open),
        RowKind::Mail {
            peer,
            body,
            keep_breaks,
            at,
            sent,
        } => cards::mail(
            s,
            theme,
            key,
            peer,
            (body, *keep_breaks),
            at,
            sent.as_ref(),
            open,
        ),
        RowKind::Origin {
            badge,
            title,
            session_id,
            task,
            body,
            at,
        } => cards::origin(
            s,
            theme,
            key,
            (badge, title, *task),
            session_id.as_deref(),
            body,
            at,
            open,
        ),
        RowKind::Access(request) => cards::access(s, theme, request),
        RowKind::Quota(limit) => cards::quota(theme, key, limit, open),
        RowKind::Reply {
            text,
            streaming,
            duration_ms,
        } => reply(
            s,
            session_id,
            theme,
            (key, r.key.as_str(), overlay_depth.is_some()),
            text,
            (*streaming, *duration_ms),
            narrow,
            reduced_motion,
        ),
        RowKind::Thinking {
            text,
            active,
            duration_ms,
        } => thinking::view(
            s,
            theme,
            key,
            text,
            (*active, *duration_ms),
            open,
            narrow,
            reduced_motion,
        ),
        RowKind::Tool { call, running } => tool::view_in(
            s,
            session_id,
            overlay_depth,
            theme,
            key,
            call,
            *running,
            open,
            narrow,
            reduced_motion,
        ),
        RowKind::ToolGroup { calls } => tool_group::view(
            s,
            session_id,
            overlay_depth.is_some(),
            theme,
            key,
            calls,
            open,
            narrow,
            reduced_motion,
        ),
        RowKind::Turn {
            fold,
            status,
            open,
            can_toggle,
        } => turn(theme, key, fold, *status, *open, *can_toggle),
        RowKind::Compaction { summary } => compaction(s, theme, key, summary, narrow, open),
        RowKind::Note {
            title,
            text,
            failed,
        } => cards::note(s, theme, key, title, text, *failed, open),
    };
    let entering = s.app_prefs.message_animations
        && !reduced_motion
        && entrance::row_eligible(&r.kind)
        && s.transcript_chat(session_id, overlay_depth.is_some())
            .is_some_and(|c| c.is_entering(&r.key));
    let body = if entering {
        entrance::wrap(key, body)
    } else {
        body
    };
    col()
        .w_full()
        .items_center()
        .pt(above(r.gap))
        .child(chat::column(narrow).child(body))
}

fn day(theme: &Theme, label: &str) -> El {
    row().w_full().justify_center().child(
        text(label.to_owned())
            .font(theme.text(size::SMALL, 600.0))
            .color(theme.faint),
    )
}

/// Element key of the bubble around what the person wrote in row `key`.
pub fn bubble_key(key: &str) -> String {
    format!("bubble-{key}")
}

/// What the person wrote: a bubble at the right.
#[allow(clippy::too_many_arguments)]
fn user(
    s: &State,
    session_id: &str,
    theme: &Theme,
    key: &str,
    message: &str,
    at: &str,
    telegram: bool,
    delivery: Option<&(String, Delivery)>,
    (compacting, summarizing, compacting_since_ms, reduced_motion): (bool, bool, Option<i64>, bool),
    narrow: bool,
) -> El {
    let split = crate::model::attachments::split_attachments(message);
    let has_attachments = !split.images.is_empty() || !split.files.is_empty();
    let bubble_style = s.app_prefs.user_bubble_style;
    let colors = bubble::user_colors(theme, bubble_style);
    let mut inner = col().max_w_full().items_end();
    if !split.images.is_empty() {
        let neighbours: Vec<crate::ui::viewer::ViewerItem> = split
            .images
            .iter()
            .map(|img| crate::ui::viewer::ViewerItem {
                key: crate::model::pictures::PictureKey::Attachment {
                    session_id: if img.session_id.is_empty() {
                        session_id.to_owned()
                    } else {
                        img.session_id.clone()
                    },
                    name: img.name.clone(),
                },
                caption: img.name.clone(),
                name: img.name.clone(),
                opener_key: format!("sent-img-{}", img.name),
            })
            .collect();
        let mut thumbs = row().flex_wrap().justify_end().gap(space::XS + 2.0);
        for (idx, img) in split.images.iter().enumerate() {
            thumbs = thumbs.child(pictures::sent_thumbnail(
                s,
                theme,
                session_id,
                img,
                &neighbours,
                idx,
                reduced_motion,
            ));
        }
        if !split.text.is_empty() || !split.files.is_empty() {
            thumbs = thumbs.pb(space::S);
        }
        inner = inner.child(thumbs);
    }
    if !split.files.is_empty() {
        let mut files = row()
            .flex_wrap()
            .justify_end()
            .gap(space::XS + 2.0)
            .role("group")
            .label("Attached files");
        for file in &split.files {
            files = files.child(super::file_download::chip(s, theme, session_id, key, file));
        }
        if !split.text.is_empty() {
            files = files.pb(space::S);
        }
        inner = inner.child(files);
    }
    if !split.text.is_empty() {
        inner = inner.child(bubble::user_markdown::<State>(
            theme,
            key,
            &split.text,
            bubble_style,
        ));
    }
    let bubble = col()
        .key(bubble_key(key))
        .max_w_full()
        .px(if has_attachments && split.text.is_empty() {
            space::S
        } else {
            space::L
        })
        .py(if has_attachments && split.text.is_empty() {
            space::S
        } else {
            space::M
        })
        .radius(radius::L)
        .fill(colors.fill)
        .border(1.0, colors.border)
        .child(inner);
    // As in the web app, the button copies what was written, not the names of what came with it.
    let copy = (!split.text.is_empty()).then(|| {
        let written = split.text.clone();
        copy::button(
            s,
            theme,
            &format!("copy-msg-{key}"),
            "Copy message",
            narrow,
            move |_| written.clone(),
        )
    });
    // "Copy" and the time show together: always on a phone, else on hover and keyboard focus.
    let mut strip = row().gap(space::S).center_y();
    let below = match delivery {
        Some((id, delivery)) => {
            let line = delivery_line(
                theme,
                id,
                delivery,
                (compacting, summarizing, compacting_since_ms, reduced_motion),
            );
            row()
                .w_full()
                .justify_end()
                .center_y()
                .gap(space::S)
                .children(copy)
                .child(col().min_w(0.0).child(line))
        }
        // As tall as the "Sending…" line it replaces.
        None => {
            let mut stamp = kit::stamp(theme, &time::clock(at));
            if !narrow {
                stamp = stamp.group_opacity(0.0, 1.0);
            }
            strip = strip.children(copy).child(stamp);
            if telegram {
                strip = strip.child(kit::meta_line(
                    theme,
                    &kit::icons::PLANE,
                    "via Telegram",
                    theme.faint,
                ));
            }
            strip.min_h(theme.text(size::SMALL, 500.0).line_height)
        }
    };
    let bubble = match delivery {
        // Not in the chat yet: drawn fainter.
        Some(_) => bubble.opacity(0.72),
        None => bubble,
    };
    col()
        .w_full()
        .items_end()
        .gap(space::XS)
        .hover_group()
        .pl(space::XXL + space::XXL)
        .child(bubble)
        .child(below)
}

/// What an unconfirmed message says about itself, and what can be done about it.
fn delivery_line(
    theme: &Theme,
    id: &str,
    delivery: &Delivery,
    (compacting, summarizing, compacting_since_ms, reduced_motion): (bool, bool, Option<i64>, bool),
) -> El {
    let action = |name: &str, label: &str, run: fn(&mut State, &str)| {
        let id = id.to_owned();
        kit::link_button(
            theme,
            &format!("{name}-{id}"),
            label,
            move |s: &mut State| run(s, &id),
        )
    };
    match delivery {
        Delivery::Sending => kit::delivery_line(theme, Tone::Neutral, "Sending…", Vec::new()),
        Delivery::Held => kit::delivery_line(theme, Tone::Neutral, "Not sent yet", Vec::new()),
        Delivery::Queued => {
            kit::delivery_line(theme, Tone::Neutral, "Sends when the turn ends", Vec::new())
        }
        Delivery::Waiting {
            can_force,
            forcing,
            held,
        } => {
            if compacting && *held {
                let elapsed = compacting_since_ms.map(|ms| {
                    let now = chrono::Utc::now().timestamp_millis();
                    kit::format_duration((now - ms).max(0))
                });
                let mut status = row()
                    .gap(space::XS)
                    .center_y()
                    .child(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
                    .child(
                        text("Sending after compaction")
                            .font(theme.text(size::SMALL - 1.0, 400.0))
                            .color(theme.faint),
                    );
                if let Some(el_txt) = elapsed {
                    status = status.child(
                        text(el_txt)
                            .font(theme.text(size::SMALL - 1.0, 400.0))
                            .font_features([(*b"tnum", 1)])
                            .color(theme.faint),
                    );
                }
                return row()
                    .w_full()
                    .justify_end()
                    .gap(space::S)
                    .center_y()
                    .child(status)
                    .child(action("edit", "Edit", State::take_back))
                    .child(action("remove", "Remove", State::remove_waiting));
            }
            let label = match (held, forcing) {
                (true, _) if summarizing => "Sends after the summary",
                (true, _) => "Held until the bot is free",
                (_, true) => "Interrupting to deliver…",
                _ => "Waiting for the bot to take it",
            };
            let mut actions = Vec::new();
            if *can_force && !forcing && !compacting {
                actions.push(action("force", "Send now", State::force_send));
            }
            if *held {
                actions.push(action("edit", "Take back", State::take_back));
            }
            kit::delivery_line(theme, Tone::Neutral, label, actions)
        }
        Delivery::Failed(why) => kit::delivery_line(
            theme,
            Tone::Danger,
            &format!("Not sent. {why}."),
            vec![
                action("resend", "Retry", State::resend),
                action("edit", "Edit", State::take_back),
            ],
        ),
    }
}

/// The agent's words, with the button that copies them under it.
#[allow(clippy::too_many_arguments)]
fn reply(
    s: &State,
    session_id: &str,
    theme: &Theme,
    (key, message_id, in_overlay): (&str, &str, bool),
    source: &str,
    (streaming, duration_ms): (bool, Option<i64>),
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let max_w = if narrow { 340.0 } else { chat::COLUMN - 48.0 };
    let body = pictures::reply_markdown(
        s,
        session_id,
        theme,
        key,
        source,
        narrow,
        max_w,
        reduced_motion,
    );
    // The line under the words holds its height while they arrive, so that nothing moves when
    // the button comes.
    let mut foot = row().w_full().min_h(20.0).gap(space::S).center_y();
    if !streaming {
        if let Some(ms) = duration_ms.filter(|ms| *ms > 0) {
            foot = foot.child(kit::stamp(theme, &kit::format_duration(ms)));
        }
        let id = message_id.to_owned();
        let session_id = session_id.to_owned();
        foot = foot.child(copy::button(
            s,
            theme,
            &format!("copy-msg-{key}"),
            "Copy message",
            narrow,
            // The source as it is stored, not as it is drawn.
            move |s: &State| s.message_text(&session_id, &id, in_overlay),
        ));
    }
    col()
        .w_full()
        .gap(space::XS)
        .hover_group()
        .child(body)
        .child(foot)
}

/// The line a turn's steps fold into.
fn turn(
    theme: &Theme,
    key: &str,
    fold_key: &str,
    status: TurnStatus,
    open: bool,
    can_toggle: bool,
) -> El {
    let (label, color) = match status {
        // Running turns report their phase in the single `activity_line` at the bottom.
        TurnStatus::Running => return col(),
        TurnStatus::Done => ("Worked", theme.faint),
        TurnStatus::Interrupted => ("Interrupted", theme.muted),
        TurnStatus::Failed => ("Failed", theme.danger),
    };
    let fold_key = fold_key.to_owned();
    // Not the row's own key: a click aimed at it has to reach the line, not the row.
    let element = format!("fold-{key}");
    let held = element.clone();
    let press = can_toggle.then_some({
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(held.clone());
            s.toggle_turn(&fold_key);
        }
    });
    kit::fold_line(theme, &element, label, color, open, press)
}

fn compaction(s: &State, theme: &Theme, key: &str, summary: &str, narrow: bool, open: bool) -> El {
    let element = format!("line-{key}");
    let row_key = key.to_owned();
    let held = element.clone();
    let press = (!summary.is_empty()).then_some({
        move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(held.clone());
            s.toggle(&row_key);
        }
    });
    let divider = kit::divider(theme, &element, "Context compacted", open, press);
    if !open || summary.is_empty() {
        return divider;
    }
    col().w_full().gap(space::M).child(divider).child(
        col()
            .w_full()
            .px(space::L)
            .py(space::M)
            .radius(radius::L)
            .fill(theme.panel)
            .border(1.0, theme.hairline)
            .child(kit::markdown_decorated::<State>(
                theme,
                key,
                summary,
                Prose {
                    card: true,
                    breaks: false,
                },
                kit::alt_text(theme),
                |document| copy::code_buttons(s, theme, key, narrow, document),
            )),
    )
}
