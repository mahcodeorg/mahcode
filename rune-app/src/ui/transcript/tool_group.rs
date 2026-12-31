//! Collapsible accordion card for 2+ consecutive quiet tool calls.

use rune::{El, Tx, col, row, text};

use crate::model::rows::GroupedCall;
use crate::model::tool_label::run_sentence_refs;
use crate::ui::State;
use crate::ui::kit::{self, Theme, icons, radius, size};

#[allow(clippy::too_many_arguments)]
pub fn view(
    s: &State,
    session_id: &str,
    in_overlay: bool,
    theme: &Theme,
    key: &str,
    calls: &[GroupedCall],
    folded: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let open = !folded;
    let chat = s.transcript_chat(session_id, in_overlay);
    let proc_map = chat.map(|c| &c.process_by_call);
    let proc_list = chat.map(|c| c.processes.list.as_slice()).unwrap_or(&[]);
    let process_target = |call_id: &str| {
        let process = proc_list
            .iter()
            .find(|p| p.tool_call_id.as_deref() == Some(call_id))?;
        Some((session_id.to_owned(), process.id.clone()))
    };
    let head_running_proc = (!open)
        .then(|| {
            calls.iter().find_map(|c| {
                let status = proc_map.and_then(|m| m.get(&c.call.id))?;
                if status.0 == "running" {
                    Some((status, process_target(&c.call.id)))
                } else {
                    None
                }
            })
        })
        .flatten();
    let running = calls
        .iter()
        .any(|c| c.running && c.call.result.is_none() && !c.call.is_error);
    let failed = calls.iter().filter(|c| c.call.is_error).count();
    let interrupted = calls
        .iter()
        .filter(|c| !c.running && c.call.result.is_none() && !c.call.is_error)
        .count();

    let sentence = run_sentence_refs(calls.iter().map(|c| (&c.call, c.running)));
    let (chip_label, chip_fg, chip_bg, chip_border) = if running {
        (
            "Running".to_owned(),
            theme.accent,
            theme.accent.alpha(0.1),
            None,
        )
    } else if failed > 0 {
        (
            format!("{failed} failed"),
            theme.danger,
            theme.danger.alpha(0.1),
            Some(theme.danger.alpha(0.3)),
        )
    } else if interrupted > 0 {
        (
            format!("{interrupted} interrupted"),
            theme.faint,
            theme.raised.alpha(0.6),
            Some(theme.border.alpha(0.6)),
        )
    } else {
        (
            "Done".to_owned(),
            theme.success,
            theme.success.alpha(0.1),
            None,
        )
    };

    let mark = if running {
        kit::spinner_ring(theme, 14.0, theme.accent, reduced_motion)
    } else if failed > 0 {
        icons::view(&icons::CLOSE, 14.0, theme.danger)
    } else if interrupted > 0 {
        icons::view(&icons::MINUS, 14.0, theme.faint)
    } else {
        icons::view(&icons::TICK, 14.0, theme.success)
    };

    let mut chip = row()
        .px(8.0)
        .py(2.0)
        .radius(radius::PILL)
        .fill(chip_bg)
        .shrink_by(0.0);
    if let Some(border) = chip_border {
        chip = chip.border(1.0, border);
    }
    let chip = chip.child(
        text(chip_label.clone())
            .font(theme.text(size::TINY, 500.0))
            .color(chip_fg),
    );

    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let head_key = format!("line-{key}");
    let kept = head_key.clone();
    let toggle_key = key.to_owned();
    let proc_label = head_running_proc
        .as_ref()
        .map(|((status, _), _)| super::process_chip::label(status, false));
    let a11y_label = match &proc_label {
        Some(lbl) => format!(
            "{sentence}, {lbl}, {chip_label}, {}",
            if open { "expanded" } else { "collapsed" }
        ),
        None => format!(
            "{sentence}, {chip_label}, {}",
            if open { "expanded" } else { "collapsed" }
        ),
    };
    let head = kit::focusable(row(), theme)
        .key(head_key)
        .grow(1.0)
        .min_w(0.0)
        .min_h(36.0)
        .px(12.0)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .role("button")
        .label(a11y_label)
        .hover_fill(theme.raised.alpha(0.6))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.keep_on_screen(kept.clone());
            s.toggle(&toggle_key);
        })
        .child(row().size(16.0, 16.0).shrink_by(0.0).center().child(mark))
        .child(
            text(sentence)
                .font(theme.text(size::SMALL, 500.0))
                .color(if failed > 0 {
                    theme.danger
                } else {
                    theme.muted
                })
                .min_w(0.0)
                .truncate()
                .grow(1.0),
        );
    let head = if let Some(((status, exit_code), open_target)) = head_running_proc {
        // Keep the interactive process chip as a sibling so buttons never nest inside buttons.
        row()
            .w_full()
            .pr(12.0)
            .gap(8.0)
            .center_y()
            .child(head)
            .child(super::process_chip::view_pressable(
                theme,
                key,
                status,
                *exit_code,
                narrow,
                reduced_motion,
                open_target,
            ))
            .child(chip)
            .child(icons::view(chevron, 14.0, theme.faint))
    } else {
        head.child(chip)
            .child(icons::view(chevron, 14.0, theme.faint))
    };

    let border_color = if failed > 0 {
        theme.danger.alpha(0.4)
    } else {
        theme.user_border
    };
    let card = col()
        .w_full()
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(theme.user_surface)
        .border(1.0, border_color)
        .child(head);
    if !open {
        return card;
    }
    let mut body = col()
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(2.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.6));
    for gc in calls {
        let scoped_key;
        let call_key = if in_overlay {
            scoped_key = format!("{key}-{}", gc.key);
            scoped_key.as_str()
        } else {
            gc.key.as_str()
        };
        let call_open = s.expanded.contains(call_key);
        body = body.child(
            col()
                .key(call_key.to_owned())
                .w_full()
                .child(super::tool::quiet_row(
                    s,
                    theme,
                    call_key,
                    &gc.call,
                    gc.running,
                    call_open,
                    narrow,
                    reduced_motion,
                    proc_map.and_then(|m| m.get(&gc.call.id)),
                    process_target(&gc.call.id),
                )),
        );
    }
    card.child(body)
}
