//! Reading tab of the Live compaction inspection modal (`CompactionReadingTab.tsx`).

use std::borrow::Cow;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use rune::{Anim, Color, El, ScrollSpec, Spring, col, el, row, text};

use super::super::State;
use super::super::kit::{Theme, focusable, format_commas, icons, radius, size, space};
use crate::model::compaction::{CompactionInputItem, CompactionLiveInput};

#[allow(clippy::too_many_arguments)]
pub(super) fn reading_tab(
    input: Option<&CompactionLiveInput>,
    model: Option<&str>,
    prev_open: bool,
    prev_checkpoint_rc: &Rc<str>,
    theme: &Theme,
    width: f32,
    height: f32,
    reduced_motion: bool,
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
        let anim: Anim = if reduced_motion {
            Anim::INSTANT
        } else {
            Anim::from(Spring::smooth(0.28, 0.0))
        };
        let chevron = el()
            .key("compaction-prev-chevron")
            .center()
            .rotate(if prev_open { FRAC_PI_2 } else { 0.0 })
            .rotate_motion(anim)
            .child(icons::view(&icons::CHEVRON_RIGHT, 13.0, theme.muted));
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
                    .child(chevron)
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
                .font_features([(*b"tnum", 1)])
                .color(theme.faint),
            );
        let prev_scroll = col()
            .key("compaction-prev-scroll")
            .w_full()
            .max_h(224.0)
            .px(space::M)
            .py(space::S)
            .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                text(prev_checkpoint_rc)
                    .font(theme.mono(size::TINY))
                    .color(theme.fg.alpha(0.9))
                    .wrap()
                    .selectable(true)
                    .w_full(),
            );
        let prev_wrap = col()
            .key("compaction-prev-body-wrap")
            .w_full()
            .animated_height_auto(prev_open, anim)
            .clip_rounded(0.0)
            .child(
                col()
                    .w_full()
                    .opacity(if prev_open { 1.0 } else { 0.0 })
                    .opacity_motion(anim)
                    .child(prev_scroll),
            );
        let prev_card = col()
            .key("compaction-prev-card")
            .w_full()
            .radius(radius::M)
            .fill(theme.canvas.alpha(0.5))
            .border(1.0, theme.border)
            .child(head)
            .child(prev_wrap);
        out = out.child(prev_card);
    }

    let omitted = if input.omitted_messages > 0 {
        format!(" shown, {} omitted", input.omitted_messages)
    } else {
        String::new()
    };
    let count = input.older_messages.len();
    let row_theme = RowTheme::from_theme(theme);
    let list_scroll = col()
        .key("compaction-reading-list")
        .w_full()
        .max_h(height * 0.40)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .key("compaction-reading-vrows")
                .w_full()
                .gap(space::XS + 2.0)
                .virtual_rows_version(count)
                .virtual_rows(
                    count,
                    68.0,
                    |s: &State, i| {
                        let ts = s
                            .overview
                            .compaction_live
                            .as_ref()
                            .and_then(|ses| ses.live.as_ref())
                            .and_then(|l| l.input.as_ref())
                            .and_then(|inp| inp.older_messages.get(i))
                            .map_or(0, |m| m.created_at);
                        Cow::Owned(format!("old-{ts}-{i}"))
                    },
                    move |s: &State, i| {
                        let item = s
                            .overview
                            .compaction_live
                            .as_ref()
                            .and_then(|ses| ses.live.as_ref())
                            .and_then(|l| l.input.as_ref())
                            .and_then(|inp| inp.older_messages.get(i));
                        match item {
                            Some(item) => message_row(item, &row_theme),
                            None => el().h(1.0),
                        }
                    },
                ),
        );
    out.child(
        col()
            .w_full()
            .gap(space::XS + 2.0)
            .child(
                text(format!("Older messages ({count}{omitted})"))
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.muted),
            )
            .child(list_scroll),
    )
}

#[derive(Clone, Copy)]
struct RowTheme {
    accent: Color,
    success: Color,
    warn: Color,
    fg: Color,
    muted: Color,
    faint: Color,
    canvas: Color,
    hairline: Color,
    micro: rune::TextStyle,
    mono_tiny: rune::TextStyle,
}

impl RowTheme {
    fn from_theme(theme: &Theme) -> Self {
        Self {
            accent: theme.accent,
            success: theme.success,
            warn: theme.warn,
            fg: theme.fg,
            muted: theme.muted,
            faint: theme.faint,
            canvas: theme.canvas,
            hairline: theme.hairline,
            micro: theme.text(size::MICRO, 500.0),
            mono_tiny: theme.mono(size::TINY),
        }
    }
}

fn message_row(item: &CompactionInputItem, t: &RowTheme) -> El {
    let (bg, fg) = match item.role.as_str() {
        "user" => (t.accent.alpha(0.15), t.accent),
        "assistant" => (t.success.alpha(0.15), t.success),
        "tool" => (t.warn.alpha(0.15), t.warn),
        _ => (t.fg.alpha(0.10), t.muted),
    };
    let preview = if item.preview.is_empty() {
        "(empty)".to_owned()
    } else {
        item.preview.clone()
    };
    let role_pill = row().px(6.0).py(2.0).radius(4.0).fill(bg).center_y().child(
        text(item.role.to_uppercase())
            .font(t.micro.tracking(0.4))
            .color(fg),
    );
    col()
        .w_full()
        .px(space::S + 2.0)
        .py(space::S)
        .gap(space::XS)
        .radius(radius::M)
        .fill(t.canvas.alpha(0.4))
        .border(1.0, t.hairline)
        .child(
            row()
                .w_full()
                .center_y()
                .child(role_pill)
                .child(el().grow(1.0))
                .child(
                    text(format!("{} chars", format_commas(item.chars)))
                        .font(t.micro)
                        .font_features([(*b"tnum", 1)])
                        .color(t.faint),
                ),
        )
        .child(
            text(preview)
                .font(t.mono_tiny)
                .color(t.fg.alpha(0.85))
                .wrap()
                .selectable(true)
                .w_full(),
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
                .font(theme.text(size::MICRO, 500.0).tracking(0.5))
                .color(theme.faint),
        )
        .child(
            text(value.to_owned())
                .font(val_font)
                .font_features([(*b"tnum", 1)])
                .color(theme.fg)
                .truncate(),
        )
}
