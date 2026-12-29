//! Overview's animated CompactionCard and the Live compaction inspection dialog.
//!
//! Mirrors `CompactionCard.tsx`, `CompactionLiveModal.tsx`, and `CompactionReadingTab.tsx`.

use rune::{El, MaintainVisibleContentPosition, ScrollSpec, Tx, col, el, row, text};

use super::super::State;
use super::super::kit::{
    self, Condense, CondenseStage, Look, Segment, Shimmer, SnakeBorder, Theme, Tone,
    WAITING_FOR_SLOT, focusable, format_commas, format_duration, icons, radius, retry_text, size,
    space, stage_label, words_text,
};
use super::compaction_state::{CompactionLiveSession, CompactionTab, CopyState};
use crate::model::compaction::{
    CompactionLiveInput, CompactionLiveSnapshot, CompactionLiveStatus, SummaryProgressStage,
    approx_k_chars,
};
use crate::model::types::Bot;

pub fn to_kit_stage(stage: SummaryProgressStage) -> CondenseStage {
    match stage {
        SummaryProgressStage::Waiting => CondenseStage::Waiting,
        SummaryProgressStage::Reading => CondenseStage::Reading,
        SummaryProgressStage::Thinking => CondenseStage::Thinking,
        SummaryProgressStage::Writing => CondenseStage::Writing,
        SummaryProgressStage::Finishing => CondenseStage::Finishing,
    }
}

/// The animated overview card for a running compaction. Always mounted inside a `slide_in` wrapper
/// so it slides open and closed without jumping the sections below.
pub fn card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> El {
    let running = bot.compacting;
    let chat = s.chats.get(&bot.session_id);
    let progress = chat.map(|c| &c.summary_progress);
    let stage = progress.map_or(CondenseStage::Reading, |p| to_kit_stage(p.stage()));
    let since_ms = chat.and_then(|c| c.summary_started_at_ms);
    let now_ms = chrono::Utc::now().timestamp_millis();

    if !running && !s.overview.compaction_was_running {
        return col().key("overview-compaction-slot");
    }

    let waiting = stage == CondenseStage::Waiting;
    let retry = if waiting {
        None
    } else {
        progress.and_then(|p| p.retry.as_ref())
    };
    let note = if waiting {
        Some(WAITING_FOR_SLOT.to_owned())
    } else {
        retry.map(|r| retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
    };
    let words = if stage == CondenseStage::Writing {
        words_text(progress.map_or(0, |p| p.words))
    } else {
        None
    };
    let lively = running && note.is_none();
    let session_id = bot.session_id.clone();

    let mut head = row().w_full().gap(space::S).items_baseline().child(
        kit::shimmer(
            theme,
            Shimmer {
                key: "overview-compaction-title".to_owned(),
                font: theme.text(size::SMALL, 550.0),
                color: Some(theme.muted),
                highlight: None,
                active: lively,
                reduced_motion,
            },
            "Compacting context…",
        )
        .grow(1.0)
        .min_w(0.0),
    );
    if let Some(since) = since_ms {
        head = head.child(
            text(format_duration((now_ms - since).max(0)))
                .key("overview-compaction-elapsed")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }

    let detail = if let Some(n) = note {
        text(n)
            .font(theme.text(size::TINY, 400.0))
            .color(theme.shades(Tone::Warn).ink)
            .truncate()
    } else {
        text(words.unwrap_or_else(|| "Recent messages are kept as they are.".to_owned()))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint)
            .truncate()
    };

    let content = row()
        .w_full()
        .gap(space::S + 2.0)
        .center_y()
        .px(space::M)
        .py(space::S + 2.0)
        .child(kit::condense(
            theme,
            Condense {
                key: "overview-compaction-condense".to_owned(),
                stage,
                size: 36.0,
                reduced_motion,
            },
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(head)
                .child(kit::stage_in(
                    theme,
                    format!("overview-compaction-stage-{}", stage.as_str()),
                    stage_label(stage),
                    size::TINY,
                    theme.muted,
                    reduced_motion,
                ))
                .child(detail),
        )
        .child(icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.faint));

    let btn = focusable(row(), theme)
        .key("overview-compaction-card")
        .w_full()
        .radius(radius::L - 1.5)
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label("Inspect live compaction")
        .on_press(move |s: &mut State| s.open_compaction_live(&session_id))
        .child(content);

    let framed = col().w_full().py(2.0).child(kit::snake_border(
        theme,
        SnakeBorder {
            key: "overview-compaction-border".to_owned(),
            active: lively,
            reduced_motion,
            ..Default::default()
        },
        btn,
    ));
    kit::slide_in("overview-compaction-slot", running, reduced_motion, framed)
}

/// The Live compaction modal dialog.
pub fn dialog(s: &State, theme: &Theme, width: f32) -> Option<El> {
    let ses = s.overview.compaction_live.as_ref()?;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed_ms = ses.elapsed_ms(now_ms);

    let body_inner = if ses.loading {
        row()
            .w_full()
            .gap(space::S)
            .center_y()
            .py(space::L)
            .child(kit::spinner_ring(theme, 14.0, theme.accent, false))
            .child(
                text("Loading compaction details…")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            )
    } else if let Some(err) = &ses.error {
        kit::notice(theme, "compaction-live-error", Tone::Danger, err.clone())
    } else if let Some(live) = &ses.live {
        loaded_body(ses, live, elapsed_ms, theme, width)
    } else {
        text("No active or recent compaction found for this session.")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .py(space::M)
    };

    let body = col()
        .key("compaction-live-body")
        .w_full()
        .min_h(220.0)
        .max_h(520.0)
        .shrink_by(1.0)
        .px(space::L)
        .pb(space::L)
        .gap(space::M)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body_inner);

    let modal_w = (width - 2.0 * space::M).clamp(280.0, 680.0);
    Some(kit::dialog(
        theme,
        kit::Dialog {
            key: "compaction-live-dialog",
            title: "Live compaction",
            subtitle: None,
            width: modal_w,
            body,
            footer: None,
        },
        State::close_compaction_live,
    ))
}

fn loaded_body(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    elapsed_ms: i64,
    theme: &Theme,
    width: f32,
) -> El {
    let mut stack = col()
        .w_full()
        .gap(space::M)
        .child(metadata_strip(live, elapsed_ms, theme));

    if live.queued {
        stack = stack.child(kit::notice(
            theme,
            "compaction-queued",
            Tone::Warn,
            WAITING_FOR_SLOT,
        ));
    } else if let Some(retry) = &live.retry {
        stack = stack.child(kit::notice(
            theme,
            "compaction-retry",
            Tone::Warn,
            retry_text(retry.attempt, retry.max_retries, retry.retry_in_seconds),
        ));
    }

    if let Some(reason) = &live.quality_retry_reason {
        stack = stack.child(kit::notice(
            theme,
            "compaction-quality-retry",
            Tone::Accent,
            format!("Quality retry (attempt {}): {reason}", live.attempt),
        ));
    }

    if live.status == CompactionLiveStatus::Failed
        && let Some(err) = &live.error
    {
        stack = stack.child(kit::notice(
            theme,
            "compaction-failed-banner",
            Tone::Danger,
            err.clone(),
        ));
    }

    let reading_label = match &live.input {
        Some(input) => format!("Reading ({})", input.older_message_count),
        None => "Reading".to_owned(),
    };
    let tabs = [
        Segment::new(CompactionTab::Live, "Live"),
        Segment::new(CompactionTab::Reading, reading_label),
    ];
    stack = stack.child(kit::segmented(
        theme,
        "compaction-tabs",
        "Compaction view",
        &tabs,
        ses.tab,
        |s: &mut State, tab| {
            if let Some(ses) = s.overview.compaction_live.as_mut() {
                ses.tab = tab;
            }
        },
    ));

    match ses.tab {
        CompactionTab::Live => stack.child(live_tab(ses, live, theme).key("compaction-tab-live")),
        CompactionTab::Reading => stack.child(
            reading_tab(
                live.input.as_ref(),
                live.model.as_deref(),
                ses.prev_open,
                theme,
                width,
            )
            .key("compaction-tab-reading"),
        ),
    }
}

fn metadata_strip(live: &CompactionLiveSnapshot, elapsed_ms: i64, theme: &Theme) -> El {
    let (badge_label, tone) = if live.status == CompactionLiveStatus::Running {
        (live.stage.badge(), Tone::Accent)
    } else {
        let t = match live.status {
            CompactionLiveStatus::Completed => Tone::Success,
            CompactionLiveStatus::Failed => Tone::Danger,
            CompactionLiveStatus::Stopped => Tone::Neutral,
            CompactionLiveStatus::Running => Tone::Accent,
        };
        (live.status.badge(), t)
    };
    let mut strip = row()
        .w_full()
        .flex_wrap()
        .gap(space::S)
        .px(space::M)
        .py(space::S)
        .radius(radius::M)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline)
        .center_y()
        .child(kit::badge(theme, tone, None, badge_label));

    if live.attempt > 1 {
        strip = strip.child(kit::badge(
            theme,
            Tone::Warn,
            None,
            &format!("Attempt {}", live.attempt),
        ));
    }
    if let Some(model) = &live.model {
        strip = strip.child(
            text(model.clone())
                .font(theme.mono(size::TINY))
                .color(theme.fg),
        );
    }
    strip = strip.child(
        text(format_duration(elapsed_ms))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint),
    );
    if let Some(input) = &live.input {
        strip = strip.child(
            text(format!(
                "{} read · {} turns kept",
                input.older_message_count, input.kept_turns
            ))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted),
        );
    }
    strip = strip.child(
        text(format!("{} words", format_commas(live.words)))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted),
    );
    if live.status == CompactionLiveStatus::Completed
        && let (Some(input), Some(after)) = (&live.input, live.tokens_after)
    {
        let before = input.context_tokens_before.unwrap_or(input.tokens_before);
        strip = strip.child(
            text(format!(
                "{} → {} tokens",
                format_commas(before),
                format_commas(after)
            ))
            .font(theme.text(size::TINY, 450.0))
            .color(theme.fg),
        );
    }
    strip
}

fn live_tab(ses: &CompactionLiveSession, live: &CompactionLiveSnapshot, theme: &Theme) -> El {
    let mut col_el = col().w_full().gap(space::M);

    if live.thinking_chars > 0
        || live.stage == crate::model::compaction::CompactionLiveStage::Thinking
    {
        let chev = if ses.thinking_open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let mut label_row = row()
            .gap(space::XS + 2.0)
            .center_y()
            .child(icons::view(chev, 13.0, theme.muted))
            .child(
                text("Thinking")
                    .font(theme.text(size::SMALL, 550.0))
                    .color(theme.muted),
            );
        if live.active && live.stage == crate::model::compaction::CompactionLiveStage::Thinking {
            label_row = label_row.child(kit::spinner_ring(theme, 11.0, theme.accent, false));
        }
        let capped = if live.thinking_truncated {
            " (capped)"
        } else {
            ""
        };
        let head = focusable(row(), theme)
            .key("compaction-thinking-toggle")
            .w_full()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .center_y()
            .role("button")
            .label("Toggle thinking")
            .on_press(|s: &mut State| {
                if let Some(ses) = s.overview.compaction_live.as_mut() {
                    ses.thinking_touched = true;
                    ses.thinking_open = !ses.thinking_open;
                }
            })
            .child(label_row.grow(1.0).min_w(0.0))
            .child(
                text(format!(
                    "{} chars{capped}",
                    format_commas(live.thinking_chars)
                ))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
            );

        let mut card = col()
            .w_full()
            .radius(radius::M)
            .fill(theme.canvas.alpha(0.6))
            .border(1.0, theme.border)
            .child(head);
        if ses.thinking_open {
            let body_text = if live.thinking_text.is_empty() {
                "Thinking…".to_owned()
            } else {
                live.thinking_text.clone()
            };
            card = card.child(
                col()
                    .key("compaction-thinking-scroll")
                    .w_full()
                    .max_h(192.0)
                    .px(space::M)
                    .py(space::S)
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                    .scroll(ScrollSpec {
                        stick_bottom: ses.thinking_at_bottom,
                    })
                    .maintain_visible_content_position(
                        MaintainVisibleContentPosition::follow_bottom(48.0),
                    )
                    .on_at_bottom(|s: &mut State, at_bottom| {
                        if let Some(ses) = s.overview.compaction_live.as_mut() {
                            ses.thinking_at_bottom = at_bottom;
                        }
                    })
                    .child(
                        text(body_text)
                            .font(theme.mono(size::TINY))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            );
        }
        col_el = col_el.child(card);
    }

    if !live.output_text.is_empty()
        || live.stage == crate::model::compaction::CompactionLiveStage::Writing
        || live.status == CompactionLiveStatus::Completed
    {
        let title = if live.status == CompactionLiveStatus::Completed {
            "Summary"
        } else {
            "Writing summary"
        };
        let mut left = row().gap(space::XS + 2.0).center_y().child(
            text(title)
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.fg),
        );
        if live.active && live.stage == crate::model::compaction::CompactionLiveStage::Writing {
            left = left.child(kit::spinner_ring(theme, 11.0, theme.accent, false));
        }
        let copy_label = match ses.copy_state {
            CopyState::Idle => "Copy",
            CopyState::Copied => "Copied",
            CopyState::Failed => "Copy failed",
        };
        let copy_icon = if ses.copy_state == CopyState::Copied {
            &icons::TICK
        } else {
            &icons::COPY
        };
        let to_copy = live.output_text.clone();
        let copy_btn = kit::small_button(
            theme,
            "compaction-copy",
            Some(copy_icon),
            copy_label,
            Look::Quiet,
            move |s: &mut State, tx: &mut Tx| {
                if to_copy.is_empty() {
                    return;
                }
                tx.copy(to_copy.clone());
                if let Some(ses) = s.overview.compaction_live.as_mut() {
                    ses.copy_state = CopyState::Copied;
                    ses.copy_clear_at = Some(tx.clock() + 1.8);
                }
            },
        );
        let capped = if live.output_truncated {
            " (capped)"
        } else {
            ""
        };
        let meta = text(format!(
            "{} words · {} chars{capped}",
            format_commas(live.words),
            format_commas(live.output_chars)
        ))
        .font(theme.text(size::TINY, 400.0))
        .color(theme.faint)
        .shrink_by(0.0);
        let head = row()
            .w_full()
            .flex_wrap()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
            .child(left.shrink_by(0.0))
            .child(el().grow(1.0).min_w(0.0))
            .child(meta)
            .child(copy_btn);
        let body = col()
            .key("compaction-output-scroll")
            .w_full()
            .max_h(340.0)
            .px(space::M)
            .py(space::M - 2.0)
            .scroll(ScrollSpec {
                stick_bottom: ses.output_at_bottom,
            })
            .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(48.0))
            .on_at_bottom(|s: &mut State, at_bottom| {
                if let Some(ses) = s.overview.compaction_live.as_mut() {
                    ses.output_at_bottom = at_bottom;
                }
            })
            .child(
                text(live.output_text.clone())
                    .font(theme.mono(size::SMALL))
                    .color(theme.fg)
                    .wrap()
                    .w_full(),
            );
        col_el = col_el.child(
            col()
                .w_full()
                .radius(radius::M)
                .fill(theme.canvas.alpha(0.7))
                .border(1.0, theme.border)
                .child(head)
                .child(body),
        );
    } else {
        let model_note = live
            .model
            .as_deref()
            .map(|m| format!(" with {m}"))
            .unwrap_or_default();
        let wait_msg = match &live.input {
            Some(input) => format!(
                "Reading {} older messages ({}){model_note}…",
                input.older_message_count,
                approx_k_chars(input.input_chars)
            ),
            None => format!(
                "Waiting for the compactor{}…",
                live.model
                    .as_deref()
                    .map(|m| format!(" ({m})"))
                    .unwrap_or_default()
            ),
        };
        let mut empty = col()
            .w_full()
            .gap(space::S)
            .px(space::M + 2.0)
            .py(space::M)
            .radius(radius::M)
            .fill(theme.canvas.alpha(0.5))
            .border(1.0, theme.hairline)
            .child(
                text(wait_msg)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap(),
            );
        if live.input.is_some() {
            empty = empty.child(kit::small_button(
                theme,
                "compaction-go-reading",
                None,
                "View Reading tab",
                Look::Quiet,
                |s: &mut State| {
                    if let Some(ses) = s.overview.compaction_live.as_mut() {
                        ses.tab = CompactionTab::Reading;
                    }
                },
            ));
        }
        col_el = col_el.child(empty);
    }
    col_el
}

fn reading_tab(
    input: Option<&CompactionLiveInput>,
    model: Option<&str>,
    prev_open: bool,
    theme: &Theme,
    width: f32,
) -> El {
    let Some(input) = input else {
        return text("Input details are not ready yet.")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted);
    };
    let stats_cards = [
        ("MODEL", model.unwrap_or("—").to_owned(), true),
        (
            "OLDER READ",
            format!("{} msgs", input.older_message_count),
            false,
        ),
        (
            "KEPT VERBATIM",
            format!(
                "{} turns ({} msgs)",
                input.kept_turns, input.kept_tail_count
            ),
            false,
        ),
        (
            "PROMPT SIZE",
            format!("{} chars", format_commas(input.input_chars)),
            false,
        ),
    ];
    let mut stats = col().w_full().gap(space::S);
    if width >= 540.0 {
        let mut r = row().w_full().gap(space::S);
        for (label, value, mono) in stats_cards {
            r = r.child(stat_card(label, &value, mono, theme).grow(1.0).min_w(0.0));
        }
        stats = stats.child(r);
    } else {
        let r1 = row()
            .w_full()
            .gap(space::S)
            .child(
                stat_card(stats_cards[0].0, &stats_cards[0].1, true, theme)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                stat_card(stats_cards[1].0, &stats_cards[1].1, false, theme)
                    .grow(1.0)
                    .min_w(0.0),
            );
        let r2 = row()
            .w_full()
            .gap(space::S)
            .child(
                stat_card(stats_cards[2].0, &stats_cards[2].1, false, theme)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                stat_card(stats_cards[3].0, &stats_cards[3].1, false, theme)
                    .grow(1.0)
                    .min_w(0.0),
            );
        stats = stats.child(r1).child(r2);
    }

    let mut out = col().w_full().gap(space::M).child(stats);

    if input.has_previous_checkpoint {
        let chev = if prev_open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let head = focusable(row(), theme)
            .key("compaction-prev-toggle")
            .w_full()
            .px(space::M)
            .py(space::S)
            .gap(space::S)
            .center_y()
            .role("button")
            .label("Toggle previous checkpoint")
            .on_press(|s: &mut State| {
                if let Some(ses) = s.overview.compaction_live.as_mut() {
                    ses.prev_open = !ses.prev_open;
                }
            })
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::XS + 2.0)
                    .center_y()
                    .child(icons::view(chev, 13.0, theme.muted))
                    .child(
                        text("Previous checkpoint")
                            .font(theme.text(size::SMALL, 550.0))
                            .color(theme.muted),
                    ),
            )
            .child(
                text(format!(
                    "{} chars",
                    format_commas(input.previous_checkpoint_chars)
                ))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
            );
        let mut prev_card = col()
            .w_full()
            .radius(radius::M)
            .fill(theme.canvas.alpha(0.5))
            .border(1.0, theme.border)
            .child(head);
        if prev_open {
            prev_card = prev_card.child(
                col()
                    .w_full()
                    .max_h(220.0)
                    .px(space::M)
                    .py(space::S)
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        text(
                            input
                                .previous_checkpoint_preview
                                .clone()
                                .unwrap_or_default(),
                        )
                        .font(theme.mono(size::TINY))
                        .color(theme.fg.alpha(0.9))
                        .wrap()
                        .w_full(),
                    ),
            );
        }
        out = out.child(prev_card);
    }

    let omitted = if input.omitted_messages > 0 {
        format!(" shown, {} omitted", input.omitted_messages)
    } else {
        String::new()
    };
    let mut list = col().w_full().gap(space::XS + 2.0);
    for item in &input.older_messages {
        let tone = match item.role.as_str() {
            "user" => Tone::Accent,
            "assistant" => Tone::Success,
            "tool" => Tone::Warn,
            _ => Tone::Neutral,
        };
        let preview = if item.preview.is_empty() {
            "(empty)".to_owned()
        } else {
            item.preview.clone()
        };
        list = list.child(
            col()
                .w_full()
                .px(space::S + 2.0)
                .py(space::S)
                .gap(space::XS)
                .radius(radius::M)
                .fill(theme.canvas.alpha(0.4))
                .border(1.0, theme.hairline)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(kit::badge(theme, tone, None, &item.role.to_uppercase()))
                        .child(el().grow(1.0))
                        .child(
                            text(format!("{} chars", format_commas(item.chars)))
                                .font(theme.text(size::MICRO, 400.0))
                                .color(theme.faint),
                        ),
                )
                .child(
                    text(preview)
                        .font(theme.mono(size::TINY))
                        .color(theme.fg.alpha(0.85))
                        .wrap()
                        .w_full(),
                ),
        );
    }
    out.child(
        col()
            .w_full()
            .gap(space::XS + 2.0)
            .child(
                text(format!(
                    "Older messages ({}{omitted})",
                    input.older_messages.len()
                ))
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.muted),
            )
            .child(list),
    )
}

fn stat_card(label: &str, value: &str, mono: bool, theme: &Theme) -> El {
    let val_font = if mono {
        theme.mono(size::TINY)
    } else {
        theme.text(size::SMALL, 550.0)
    };
    col()
        .px(space::S + 2.0)
        .py(space::S)
        .gap(2.0)
        .radius(radius::M)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline)
        .child(
            text(label.to_owned())
                .font(theme.text(size::MICRO, 500.0))
                .color(theme.faint),
        )
        .child(
            text(value.to_owned())
                .font(val_font)
                .color(theme.fg)
                .truncate(),
        )
}
