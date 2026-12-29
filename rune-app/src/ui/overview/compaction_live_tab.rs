//! Live tab of the Live compaction inspection modal (`thinking_card`, `output_card`, `waiting_card`).
//! Behaviour is intentionally unchanged until Step 3.

use rune::{El, MaintainVisibleContentPosition, ScrollSpec, Tx, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, focusable, format_commas, icons, radius, size, space};
use super::compaction_state::{CompactionLiveSession, CompactionTab, CopyState};
use crate::model::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, CompactionLiveStatus, approx_k_chars,
};

pub(super) fn live_tab(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    theme: &Theme,
) -> El {
    let mut col_el = col().w_full().gap(space::M);

    if live.thinking_chars > 0 || live.stage == CompactionLiveStage::Thinking {
        col_el = col_el.child(thinking_card(ses, live, theme));
    }

    if !live.output_text.is_empty()
        || live.stage == CompactionLiveStage::Writing
        || live.status == CompactionLiveStatus::Completed
    {
        col_el = col_el.child(output_card(ses, live, theme));
    } else {
        col_el = col_el.child(waiting_card(live, theme));
    }
    col_el
}

fn thinking_card(ses: &CompactionLiveSession, live: &CompactionLiveSnapshot, theme: &Theme) -> El {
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
    if live.active && live.stage == CompactionLiveStage::Thinking {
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
                .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(
                    48.0,
                ))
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
    card
}

fn output_card(ses: &CompactionLiveSession, live: &CompactionLiveSnapshot, theme: &Theme) -> El {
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
    if live.active && live.stage == CompactionLiveStage::Writing {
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
    col()
        .w_full()
        .radius(radius::M)
        .fill(theme.canvas.alpha(0.7))
        .border(1.0, theme.border)
        .child(head)
        .child(body)
}

fn waiting_card(live: &CompactionLiveSnapshot, theme: &Theme) -> El {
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
    empty
}
