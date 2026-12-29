//! Reading tab of the Live compaction inspection modal (`CompactionReadingTab.tsx`).
//! Behaviour is intentionally unchanged until Step 3.

use rune::{El, ScrollSpec, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Theme, Tone, focusable, format_commas, icons, radius, size, space};
use crate::model::compaction::CompactionLiveInput;

pub(super) fn reading_tab(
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
