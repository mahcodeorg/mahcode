//! Live tab of the Live compaction inspection modal (`thinking_card`, `output_card`, `waiting_card`).

use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use rune::{
    Anim, Beat, Easing, El, InlineAlign, InlineBox, LoopSpec, MaintainVisibleContentPosition,
    ScrollSpec, Sequence, Spring, Tx, col, el, row, text,
};

use super::super::State;
use super::super::kit::{self, Look, Theme, focusable, format_commas, icons, radius, size, space};
use super::compaction_state::{
    COMPACTION_COPY_WAKE, CompactionLiveSession, CompactionTab, CopyState,
};
use crate::model::compaction::{
    CompactionLiveSnapshot, CompactionLiveStage, CompactionLiveStatus, approx_k_chars,
};

const CURSOR_PULSE_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(1.0),
    Beat::new(0.5).opacity(0.3).easing(Easing::EASE_IN_OUT),
    Beat::new(1.0).opacity(1.0).easing(Easing::EASE_IN_OUT),
];

pub(super) fn live_tab(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    theme: &Theme,
    width: f32,
    height: f32,
    reduced_motion: bool,
) -> El {
    let mut col_el = col().w_full().gap(space::M);

    if live.thinking_chars > 0 || live.stage == CompactionLiveStage::Thinking {
        col_el = col_el.child(thinking_card(ses, live, theme, reduced_motion));
    }

    if !ses.output_rc.is_empty()
        || live.stage == CompactionLiveStage::Writing
        || live.status == CompactionLiveStatus::Completed
    {
        col_el = col_el.child(output_card(ses, live, theme, width, height, reduced_motion));
    } else {
        col_el = col_el.child(waiting_card(live, theme));
    }
    col_el
}

fn thinking_card(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    theme: &Theme,
    reduced_motion: bool,
) -> El {
    let anim: Anim = if reduced_motion {
        Anim::INSTANT
    } else {
        Anim::from(Spring::smooth(0.28, 0.0))
    };
    let chevron = el()
        .key("compaction-thinking-chevron")
        .center()
        .rotate(if ses.thinking_open { FRAC_PI_2 } else { 0.0 })
        .rotate_motion(anim)
        .child(icons::view(&icons::CHEVRON_RIGHT, 13.0, theme.muted));
    let mut label_row = row().gap(space::XS + 2.0).center_y().child(chevron).child(
        text("Thinking")
            .font(theme.text(size::SMALL, 550.0))
            .color(theme.muted),
    );
    if live.active && live.stage == CompactionLiveStage::Thinking {
        label_row = label_row.child(kit::spinner_ring(theme, 11.0, theme.accent, reduced_motion));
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
            .font_features([(*b"tnum", 1)])
            .color(theme.faint),
        );

    let thinking_text_el = if ses.thinking_rc.is_empty() {
        text("Thinking…")
    } else {
        text(&ses.thinking_rc)
    }
    .font(theme.mono(size::TINY).italic())
    .color(theme.muted)
    .wrap()
    .selectable(true)
    .w_full();

    let body_scroll = col()
        .key("compaction-thinking-scroll")
        .w_full()
        .max_h(192.0)
        .px(space::M)
        .py(space::S)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .scroll(ScrollSpec {
            stick_bottom: ses.thinking_at_bottom,
        })
        .maintain_visible_content_position(MaintainVisibleContentPosition::follow_bottom(48.0))
        .on_at_bottom(|s: &mut State, at_bottom| {
            if let Some(ses) = s.overview.compaction_live.as_mut() {
                ses.thinking_at_bottom = at_bottom;
            }
        })
        .child(thinking_text_el);

    let body_wrap = col()
        .key("compaction-thinking-body-wrap")
        .w_full()
        .animated_height_auto(ses.thinking_open, anim)
        .clip_rounded(0.0)
        .child(
            col()
                .w_full()
                .opacity(if ses.thinking_open { 1.0 } else { 0.0 })
                .opacity_motion(anim)
                .child(body_scroll),
        );

    col()
        .key("compaction-thinking-card")
        .w_full()
        .radius(radius::M)
        .fill(theme.canvas.alpha(0.6))
        .border(1.0, theme.border)
        .child(head)
        .child(body_wrap)
}

fn output_card(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    theme: &Theme,
    width: f32,
    height: f32,
    reduced_motion: bool,
) -> El {
    let title = if live.status == CompactionLiveStatus::Completed {
        "Summary"
    } else {
        "Writing summary"
    };
    let mut left = row().gap(space::XS + 2.0).center_y().min_w(0.0).child(
        text(title)
            .font(theme.text(size::SMALL, 550.0))
            .color(theme.fg)
            .truncate(),
    );
    if live.active && live.stage == CompactionLiveStage::Writing {
        left = left.child(kit::spinner_ring(theme, 11.0, theme.accent, reduced_motion));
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
    let to_copy = Rc::clone(&ses.output_rc);
    let copy_btn = kit::small_button(
        theme,
        "compaction-copy",
        Some(copy_icon),
        copy_label,
        Look::Quiet,
        move |_: &mut State, tx: &mut Tx| {
            if to_copy.is_empty() {
                return;
            }
            tx.copy_then(
                to_copy.as_ref().to_owned(),
                |s: &mut State, res, tx: &mut Tx| {
                    if let Some(ses) = s.overview.compaction_live.as_mut() {
                        ses.copy_state = if res.is_ok() {
                            CopyState::Copied
                        } else {
                            CopyState::Failed
                        };
                        let due = tx.clock() + 1.8;
                        ses.copy_clear_at = Some(due);
                        tx.wake_at_key(COMPACTION_COPY_WAKE, due);
                    }
                },
            );
        },
    );
    let capped = if live.output_truncated {
        " (capped)"
    } else {
        ""
    };
    let meta_str = if width < 640.0 {
        format!("{} words{capped}", format_commas(live.words))
    } else {
        format!(
            "{} words · {} chars{capped}",
            format_commas(live.words),
            format_commas(live.output_chars)
        )
    };
    let meta = text(meta_str)
        .font(theme.text(size::TINY, 400.0))
        .font_features([(*b"tnum", 1)])
        .color(theme.faint)
        .shrink_by(0.0);
    let head = row()
        .key("compaction-output-head")
        .w_full()
        .px(space::M)
        .py(space::S)
        .gap(space::S)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(left.shrink_by(1.0))
        .child(el().grow(1.0).min_w(0.0))
        .child(meta)
        .child(copy_btn.shrink_by(0.0));

    let writing_cursor = live.active && live.stage == CompactionLiveStage::Writing;
    let cursor_slot = writing_cursor.then(|| {
        let mut cursor_block = el()
            .key("compaction-writing-cursor")
            .size(6.0, 14.0)
            .fill(theme.accent);
        if !reduced_motion {
            cursor_block =
                cursor_block.looping(LoopSpec::sequence(Sequence::new(CURSOR_PULSE_FRAMES)));
        }
        row().pl(2.0).size(8.0, 14.0).center_y().child(cursor_block)
    });

    let mut text_group = col().w_full().selection_group(true);
    let mono_small = theme.mono(size::SMALL);
    let chunk_count = ses.output_chunks.len();
    if chunk_count == 0 {
        let mut empty_line = text("")
            .key("compaction-out-empty")
            .font(mono_small)
            .color(theme.fg)
            .w_full();
        if let Some(cursor_wrap) = cursor_slot {
            empty_line = empty_line.inline(
                0,
                InlineBox::new(8.0, 14.0).align(InlineAlign::Middle),
                cursor_wrap,
            );
        }
        text_group = text_group.child(empty_line);
    } else {
        for (idx, chunk) in ses.output_chunks.iter().enumerate() {
            let is_last = idx + 1 == chunk_count;
            let mut chunk_el = text(chunk)
                .key(format!("compaction-out-{idx}"))
                .font(mono_small)
                .color(theme.fg)
                .wrap()
                .selectable(true)
                .w_full();
            if is_last && let Some(cursor_wrap) = cursor_slot {
                chunk_el = chunk_el.inline(
                    chunk.len(),
                    InlineBox::new(8.0, 14.0).align(InlineAlign::Middle),
                    cursor_wrap,
                );
                text_group = text_group.child(chunk_el);
                break;
            }
            text_group = text_group.child(chunk_el);
        }
    }

    let body = col()
        .key("compaction-output-scroll")
        .w_full()
        .max_h(height * 0.45)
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
        .child(text_group);
    col()
        .key("compaction-output-card")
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
    let wait_msg = if live.status != CompactionLiveStatus::Running {
        "No summary was written.".to_owned()
    } else {
        match &live.input {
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
        }
    };
    let mut empty = col()
        .key("compaction-waiting-card")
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
        empty = empty.child(row().child(kit::small_button(
            theme,
            "compaction-go-reading",
            None,
            "View Reading tab",
            Look::Quiet,
            |s: &mut State| {
                if let Some(ses) = s.overview.compaction_live.as_mut() {
                    ses.set_tab(CompactionTab::Reading);
                }
            },
        )));
    }
    empty
}
