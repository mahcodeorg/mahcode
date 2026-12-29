//! Overview's animated BotContextUpdateCard and the Bot Context modal dialog.
//!
//! Mirrors `BotContextUpdateCard.tsx` and `BotContextModal.tsx`.

use chrono::Utc;
use rune::{El, ScrollSpec, TextEdit, col, el, row, text};

use super::super::State;
use super::super::kit::{
    self, Look, Segment, Shimmer, SnakeBorder, Theme, Tone, WAITING_FOR_SLOT, focusable, icons,
    radius, retry_text, size, space,
};
use super::context_history;
use super::context_items;
use super::context_state::{BotContextSession, ContextTab, ItemDraft, UpdatePhase};
use crate::model::context::{history_text, plural, progress_text, stage_label};
use crate::model::overview::text as ov_text;
use crate::model::types::Bot;

/// The animated overview card for a running, completed, or failed Bot Context update.
pub fn update_card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> El {
    let st = &s.overview.update_card;
    if st.bot_id != bot.id || st.phase == UpdatePhase::Hidden {
        return col().key("overview-ctx-update-slot");
    }
    let running = st.phase == UpdatePhase::Running;
    let done = st.phase == UpdatePhase::Done;
    let failed = st.phase == UpdatePhase::Failed;
    let note = if running {
        if st.progress.as_ref().is_some_and(|p| p.queued) {
            Some(WAITING_FOR_SLOT.to_owned())
        } else {
            st.progress
                .as_ref()
                .and_then(|p| p.retry.as_ref())
                .map(|r| retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
        }
    } else {
        None
    };
    let waiting = running && note.is_some();
    let lively = running && !waiting;
    let headline = if done {
        "Bot Context updated"
    } else if failed {
        "Bot Context update failed"
    } else {
        "Updating Bot Context…"
    };
    let icon_el = if done {
        icons::view(&icons::CHECK, 14.0, theme.success)
    } else if failed {
        icons::view(&icons::ALERT, 14.0, theme.danger)
    } else {
        kit::spinner_ring(
            theme,
            12.0,
            if waiting { theme.muted } else { theme.accent },
            reduced_motion,
        )
    };
    let mut inner = col().w_full().gap(space::XS + 2.0).child(
        row()
            .w_full()
            .gap(space::S)
            .center_y()
            .child(icon_el)
            .child(
                kit::shimmer(
                    theme,
                    Shimmer {
                        key: "overview-ctx-update-title".to_owned(),
                        font: theme.text(size::SMALL, 550.0),
                        color: Some(if waiting { theme.muted } else { theme.fg }),
                        highlight: None,
                        active: lively,
                        reduced_motion,
                    },
                    headline,
                )
                .grow(1.0)
                .min_w(0.0),
            ),
    );

    if running {
        let stage_name = st
            .progress
            .as_ref()
            .filter(|p| !p.stage.is_empty())
            .map_or("Starting…", |p| stage_label(&p.stage));
        let part = st
            .progress
            .as_ref()
            .filter(|p| p.chunks > 1)
            .map(|p| format!("part {} of {}", p.chunk, p.chunks));
        let mut stage_row = row().w_full().gap(space::S).items_baseline().child(
            kit::stage_in(
                theme,
                format!("overview-ctx-stage-{stage_name}"),
                stage_name,
                size::TINY,
                theme.muted,
                reduced_motion,
            )
            .grow(1.0)
            .min_w(0.0),
        );
        if let Some(p) = part {
            stage_row = stage_row.child(
                text(p)
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint)
                    .shrink_by(0.0),
            );
        }
        inner = inner.child(stage_row);
        if let Some(n) = note {
            inner = inner.child(
                text(n)
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.shades(Tone::Warn).ink)
                    .truncate(),
            );
        }
        inner = inner.child(kit::bar(
            theme,
            st.furthest,
            if waiting { theme.muted } else { theme.accent },
        ));
    }
    if failed && let Some(err) = &st.error {
        inner = inner.child(
            text(err.clone())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.danger)
                .max_lines(2),
        );
    }

    let bot_id = bot.id.clone();
    let btn = focusable(row(), theme)
        .key("overview-ctx-update-card")
        .grow(1.0)
        .min_w(0.0)
        .px(space::M)
        .py(space::S + 2.0)
        .radius(radius::L - 1.5)
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label("Show Bot Context page")
        .on_press(move |s: &mut State| s.open_bot_context(&bot_id))
        .child(inner.grow(1.0).min_w(0.0));

    let mut card_content = row().w_full().items_start().child(btn);
    if failed {
        card_content =
            card_content.child(col().pt(space::XS).pr(space::XS).child(kit::icon_button(
                theme,
                "overview-ctx-update-dismiss",
                &icons::CLOSE,
                "Dismiss",
                |s: &mut State| s.overview.update_card.dismiss(),
            )));
    }

    let framed = col().w_full().py(2.0).child(kit::snake_border(
        theme,
        SnakeBorder {
            key: "overview-ctx-update-border".to_owned(),
            active: lively,
            danger: failed,
            reduced_motion,
            ..Default::default()
        },
        card_content,
    ));
    kit::slide_in("overview-ctx-update-slot", true, reduced_motion, framed)
}

/// The Bot Context modal dialog.
pub fn dialog(s: &State, theme: &Theme, width: f32) -> Option<El> {
    let ses = s.overview.context_session.as_ref()?;
    let mut stack = col().w_full().gap(space::M);

    if ses.discarding {
        stack = stack.child(
            row()
                .key("ctx-discard-bar")
                .w_full()
                .flex_wrap()
                .gap(space::S)
                .px(space::M)
                .py(space::S)
                .radius(radius::M)
                .fill(theme.shades(Tone::Warn).wash)
                .border(1.0, theme.shades(Tone::Warn).wash_border)
                .center_y()
                .child(
                    text("Discard your unsaved edit?")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(kit::small_button(
                    theme,
                    "ctx-discard-keep",
                    None,
                    "Keep editing",
                    Look::Quiet,
                    |s: &mut State| {
                        if let Some(ses) = s.overview.context_session.as_mut() {
                            ses.discarding = false;
                        }
                    },
                ))
                .child(kit::small_button(
                    theme,
                    "ctx-discard-confirm",
                    None,
                    "Discard",
                    Look::Danger,
                    State::force_close_bot_context,
                )),
        );
    }

    if let Some(data) = &ses.data {
        stack = stack.child(loaded_content(s, ses, data, theme, width));
    } else if let Some(err) = &ses.error {
        stack = stack
            .child(kit::notice(
                theme,
                "ctx-load-error",
                Tone::Danger,
                err.clone(),
            ))
            .child(kit::small_button(
                theme,
                "ctx-load-retry",
                None,
                "Retry",
                Look::Quiet,
                State::refresh_bot_context,
            ));
    } else {
        stack = stack.child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .py(space::L)
                .child(kit::spinner_ring(theme, 14.0, theme.accent, false))
                .child(
                    text("Loading Bot Context…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                ),
        );
    }

    let body = col()
        .key("bot-context-body")
        .w_full()
        .min_h(220.0)
        .max_h(540.0)
        .shrink_by(1.0)
        .px(space::L)
        .pb(space::L)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(stack);

    let modal_w = (width - 2.0 * space::M).clamp(280.0, 680.0);
    Some(kit::dialog(
        theme,
        kit::Dialog {
            key: "bot-context-dialog",
            title: "Bot Context",
            subtitle: None,
            width: modal_w,
            body,
            footer: None,
        },
        State::request_close_bot_context,
    ))
}

fn loaded_content(
    s: &State,
    ses: &BotContextSession,
    data: &crate::model::context::BotContext,
    theme: &Theme,
    width: f32,
) -> El {
    let now = Utc::now();
    let active_count = data.items.iter().filter(|i| i.status == "active").count() as u64;
    let updated = data.updated_at.and_then(ov_text::from_ms).map_or_else(
        || "never updated".to_owned(),
        |at| format!("updated {}", ov_text::ago(at, now)),
    );
    let queued = s
        .overview
        .update_card
        .progress
        .as_ref()
        .is_some_and(|p| p.queued);
    let update_disabled = ses.starting || (data.updating && !queued) || !data.enabled;
    let mut update_btn = kit::small_button(
        theme,
        "ctx-update-now",
        None,
        "Update now",
        Look::Quiet,
        State::update_bot_context_now,
    );
    if update_disabled {
        update_btn = update_btn.disabled(true).opacity(0.45);
    }

    let mut stack = col().w_full().gap(space::M - 2.0).child(
        row()
            .w_full()
            .flex_wrap()
            .gap(space::S)
            .center_y()
            .child(
                text(format!(
                    "{} · {updated} · {}",
                    ses.bot_name,
                    plural(active_count, "active item")
                ))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            )
            .child(update_btn),
    );

    if let Some(missing) = &data.utility_missing {
        let label = if missing == "private" {
            "private"
        } else {
            "general"
        };
        stack = stack.child(
            text(format!(
                "Bot notes and shortening are off: no {label} utility model is chosen."
            ))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted)
            .wrap(),
        );
    }

    if data.building && data.utility_missing.is_none() {
        let mut msg = "Reading this bot’s history for the first time. The bot gets the page when that is done, from its next compaction.".to_owned();
        if let Some(ht) = history_text(data.read_messages, data.total_messages) {
            msg.push_str(&format!("\n{ht}."));
        }
        stack = stack.child(kit::notice(theme, "ctx-building", Tone::Accent, msg));
    }

    if data.updating {
        let prog = data
            .progress
            .as_ref()
            .or(s.overview.update_card.progress.as_ref());
        let label = if prog.is_some_and(|p| !p.stage.is_empty()) {
            format!("Updating · {}", progress_text(prog))
        } else {
            "Updating…".to_owned()
        };
        stack = stack.child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(kit::spinner_ring(theme, 13.0, theme.accent, false))
                .child(
                    text(label)
                        .font(theme.text(size::TINY, 450.0))
                        .color(theme.accent)
                        .wrap(),
                ),
        );
    }

    if data.pending_messages > 0 && !data.updating {
        stack = stack.child(
            col()
                .key("ctx-pending")
                .w_full()
                .px(space::M)
                .py(space::S)
                .radius(radius::M)
                .fill(theme.fg.alpha(0.04))
                .child(
                    text(format!(
                        "{} not processed yet",
                        plural(data.pending_messages, "new message")
                    ))
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted),
                ),
        );
    }

    if let Some(last_err) = &data.last_error {
        if data.updating {
            stack = stack.child(
                text("Previous attempt failed, trying again.")
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted),
            );
        } else {
            let when = data
                .last_failed_at
                .and_then(ov_text::from_ms)
                .map_or_else(String::new, |at| format!(" {}", ov_text::ago(at, now)));
            stack = stack.child(kit::notice(
                theme,
                "ctx-last-error",
                Tone::Danger,
                format!("Last update failed{when}: {last_err}"),
            ));
        }
    }

    if let Some(err) = &ses.error {
        stack = stack.child(kit::notice(
            theme,
            "ctx-refresh-error",
            Tone::Danger,
            format!("Could not refresh: {err}"),
        ));
    }
    if let Some(err) = &ses.action_error {
        stack = stack.child(kit::notice(
            theme,
            "ctx-action-error",
            Tone::Danger,
            err.clone(),
        ));
    }

    let rendered_label = if width < 460.0 {
        "Bot sees"
    } else {
        "What the bot sees"
    };
    let tabs = [
        Segment::new(ContextTab::Items, "Items"),
        Segment::new(ContextTab::Rendered, rendered_label),
        Segment::new(ContextTab::History, "History"),
    ];
    stack = stack.child(kit::segmented(
        theme,
        "ctx-tabs",
        "Bot Context view",
        &tabs,
        ses.tab,
        |s: &mut State, tab| {
            let load_hist = if let Some(ses) = s.overview.context_session.as_mut() {
                ses.tab = tab;
                tab == ContextTab::History && ses.history.changes.is_none()
            } else {
                false
            };
            if load_hist {
                s.load_context_history(false);
            }
        },
    ));

    if ses.tab != ContextTab::Rendered {
        stack = stack.child(
            text(if data.building {
                "Your edits are kept and reach the bot with the page."
            } else {
                "Edits reach the bot with its next message."
            })
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint),
        );
    }

    if let Some(draft) = &ses.draft {
        stack = stack.child(context_items::editor(ses, draft, theme));
    }

    match ses.tab {
        ContextTab::Items => {
            if ses.draft.is_none() {
                stack = stack.child(row().key("ctx-add-row").w_full().child(kit::small_button(
                    theme,
                    "ctx-add-item",
                    Some(&icons::PLUS),
                    "Add item",
                    Look::Quiet,
                    |s: &mut State| {
                        if let Some(ses) = s.overview.context_session.as_mut() {
                            ses.save_error = None;
                            ses.discarding = false;
                            ses.draft = Some(ItemDraft {
                                base: None,
                                section: "focus".to_owned(),
                                text: TextEdit::default(),
                                pinned: true,
                            });
                        }
                    },
                )));
            }
            if data.items.is_empty() {
                let empty_msg = if data.building {
                    "Nothing here yet. The page fills as the history is read."
                } else if data.updated_at.is_none() {
                    "Nothing here yet. The page fills on the next background update, or use Update now."
                } else {
                    "The page is empty."
                };
                stack = stack.child(
                    text(empty_msg)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap(),
                );
            } else {
                stack = stack
                    .child(context_items::items_view(ses, &data.items, theme).key("ctx-tab-items"));
            }
        }
        ContextTab::Rendered => {
            stack = stack.child(context_items::rendered_tab(data, theme).key("ctx-tab-rendered"));
        }
        ContextTab::History => {
            stack = stack.child(context_history::view(ses, theme).key("ctx-tab-history"));
        }
    }
    el().w_full().child(stack)
}
