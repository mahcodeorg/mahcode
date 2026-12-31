//! Background processes section in the bot overview.

use chrono::Utc;
use rune::{El, ScrollSpec, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Head, Look, Theme, Tone, focusable, icons, radius, size, space};
use super::sections::section;
use crate::model::processes::{
    LAST_LOG_LINE_MAX, ProcessTone, command_label, last_log_line, list_view, meta, status_text,
    tone,
};
use crate::model::types::Bot;
use crate::model::wire::BackgroundProcessWire;

fn process_glyph(theme: &Theme, process: &BackgroundProcessWire, reduced_motion: bool) -> El {
    let glyph = match tone(process) {
        ProcessTone::Running => kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion),
        ProcessTone::Success => icons::view(&icons::TICK, 12.0, theme.success),
        ProcessTone::Failed => icons::view(&icons::CLOSE, 12.0, theme.danger),
        ProcessTone::Lost => text("?")
            .font(theme.text(size::SMALL, 600.0))
            .color(theme.faint),
    };
    row().w(14.0).h(14.0).shrink_by(0.0).center().child(glyph)
}

fn process_row(
    theme: &Theme,
    session_id: &str,
    process: &BackgroundProcessWire,
    tail: Option<&str>,
    now_ms: i64,
    reduced_motion: bool,
) -> El {
    let cmd = command_label(&process.command);
    let status = status_text(process);
    let row_tone = tone(process);
    let last = last_log_line(tail, LAST_LOG_LINE_MAX);
    let has_last = !last.is_empty();
    let meta_text = meta(process, now_ms);
    let key = format!("proc-row-{}", process.id);
    let open_session = session_id.to_owned();
    let open_id = process.id.clone();
    let opener_key = key.clone();

    let first_line = row()
        .w_full()
        .min_w(0.0)
        .gap(space::S)
        .center_y()
        .child(process_glyph(theme, process, reduced_motion))
        .child(
            text(cmd.clone())
                .font(theme.mono(12.0))
                .color(if row_tone == ProcessTone::Lost {
                    theme.faint
                } else {
                    theme.chat_fg
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(meta_text)
                .font(theme.text(size::TINY, 500.0))
                .font_features([(*b"tnum", 1)])
                .color(if row_tone == ProcessTone::Failed {
                    theme.danger
                } else {
                    theme.faint
                })
                .shrink_by(0.0),
        );

    let mut content = col().w_full().min_w(0.0).gap(1.0).child(first_line);
    if has_last {
        content = content.child(
            row().w_full().min_w(0.0).pl(14.0 + space::S).child(
                text(last)
                    .font(theme.mono(11.0))
                    .color(theme.faint)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            ),
        );
    }

    focusable(content, theme)
        .key(key)
        .h(if has_last { 44.0 } else { 28.0 })
        .px(space::XS)
        .justify_center()
        .radius(radius::S)
        .hover_fill(theme.fg.alpha(0.05))
        .role("button")
        .label(format!("{cmd}, {status}, open log"))
        .help(process.command.clone())
        .on_press(move |s: &mut State| {
            s.open_process_log(&open_session, &open_id, Some(opener_key.clone()));
        })
}

pub fn view(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> Option<El> {
    of_session(s, &bot.session_id, theme, reduced_motion)
}

/// The background processes of one session.
pub(crate) fn of_session(
    s: &State,
    session_id: &str,
    theme: &Theme,
    reduced_motion: bool,
) -> Option<El> {
    let chat = s.chats.get(session_id)?;
    let view = list_view(&chat.processes.list, s.overview.processes_all);
    if view.total == 0 {
        return None;
    }

    let now_ms = Utc::now().timestamp_millis();
    let mut extra_row = row().gap(space::S).center_y().min_w(0.0);
    if view.running > 0 {
        extra_row = extra_row.child(
            row()
                .gap(4.0)
                .center_y()
                .min_w(0.0)
                .child(kit::pulse_dot(
                    "processes-running-dot",
                    6.0,
                    theme.accent,
                    true,
                    reduced_motion,
                ))
                .child(
                    text(format!("{} running", view.running))
                        .font(theme.text(size::TINY, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(theme.accent)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    if view.failed > 0 {
        extra_row = extra_row.child(
            row()
                .gap(4.0)
                .center_y()
                .shrink_by(0.0)
                .child(
                    el().size(6.0, 6.0)
                        .shrink_by(0.0)
                        .radius(3.0)
                        .fill(theme.danger),
                )
                .child(
                    text(view.failed.to_string())
                        .font(theme.text(size::TINY, 500.0))
                        .font_features([(*b"tnum", 1)])
                        .color(theme.danger)
                        .shrink_by(0.0),
                ),
        );
    }
    let extra = (view.running > 0 || view.failed > 0).then_some(extra_row);

    let mut rows = col().w_full().gap(space::HAIR);
    for process in &view.rows {
        let tail = chat.processes.tails.get(&process.id).map(String::as_str);
        rows = rows.child(process_row(
            theme,
            session_id,
            process,
            tail,
            now_ms,
            reduced_motion,
        ));
    }

    let mut body = col().w_full().gap(space::HAIR);
    if s.overview.processes_all {
        body = body.child(rows.max_h(288.0).scroll(ScrollSpec {
            stick_bottom: false,
        }));
    } else {
        body = body.child(rows);
    }

    if view.has_more {
        let label = if s.overview.processes_all {
            "Show less".to_owned()
        } else {
            format!("See all ({})", view.total)
        };
        body = body.child(
            kit::small_button(
                theme,
                "processes-all",
                None,
                &label,
                Look::Quiet,
                |s: &mut State| s.overview.processes_all = !s.overview.processes_all,
            )
            .h(28.0),
        );
    }

    Some(section(
        s,
        theme,
        "processes",
        Head {
            icon: &icons::TERMINAL,
            title: "Background processes",
            count: Some((view.total.to_string(), Tone::Neutral)),
            extra,
            note: None,
            summary: None,
        },
        None,
        body,
    ))
}
