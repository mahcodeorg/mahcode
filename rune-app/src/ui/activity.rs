//! Builds the quiet status line and its expandable details drawer at the end of a transcript.

use rune::{El, Tx, WakeKey, col, el, row, text};

use super::kit::{self, Theme, size, space};
use super::{Chat, State, chat, copy};
use crate::model::activity::{
    Activity, ActivityKind, ActivityRetry, ActivitySource, command_of, derive_activity,
    display_name, pretty_json,
};
use crate::model::types::Bot;

/// Above the line, inside the chat tail: gives comfortable room below the message above (16 px),
/// and less on a phone when the line is a 32 px button (10 px), so that its text stands in the
/// same place.
const LINE_TOP: f32 = 16.0;
const BUTTON_TOP: f32 = 10.0;
/// Below the line, inside the chat tail: keeps it clear of the composer border and its focus glow
/// (20 px).
const LINE_BOTTOM: f32 = 20.0;
/// How long "Working" waits for a status that may never come.
const AWAIT_SECS: f64 = 5.0;
const AWAIT_WAKE: WakeKey = WakeKey::new(0x6177_6169_7473_u64);

/// Ends the waits for a turn's status that have run out.
pub(super) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut dirty = false;
    let mut next: Option<f64> = None;
    for chat in s.chats.values_mut() {
        let Some(limit) = &mut chat.awaiting_status else {
            continue;
        };
        let due = *limit.get_or_insert(clock + AWAIT_SECS);
        if clock >= due {
            chat.awaiting_status = None;
            dirty = true;
        } else {
            next = Some(next.map_or(due, |n| n.min(due)));
        }
    }
    if let Some(due) = next {
        tx.wake_at_key(AWAIT_WAKE, due);
    }
    dirty
}

#[allow(clippy::too_many_arguments)]
pub(super) fn view(
    s: &State,
    chat: &Chat,
    bot: Option<&Bot>,
    session: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
    read_only: bool,
) -> Option<El> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let compacting = bot.is_some_and(|b| b.compacting && !b.summarizing);
    let summarizing = bot.is_some_and(|b| b.summarizing);
    let turn_running = bot.is_some_and(|b| b.running()) || chat.running;
    let (permission_tool, question) = (
        chat.permissions.first().map(|p| p.tool_name.as_str()),
        chat.question.is_some(),
    );
    let retry = chat.activity_retry.as_ref().map(
        |(attempt, max_retries, retry_in_seconds, error, at_ms)| ActivityRetry {
            attempt: *attempt,
            max_retries: *max_retries,
            retry_in_seconds: *retry_in_seconds,
            error: error.as_str(),
            at_ms: *at_ms,
        },
    );
    let running_tools = if chat
        .running_tools
        .iter()
        .all(|tool| tool.is_subagent && chat.resolved_subagents.contains_key(&tool.call_id))
    {
        &[]
    } else {
        chat.running_tools.as_slice()
    };
    let source = ActivitySource {
        running: turn_running || compacting || chat.awaiting_status.is_some(),
        summarizing,
        compacting,
        compacting_since_ms: chat.summary_started_at_ms,
        phase: chat.phase.as_ref(),
        last_event_at_ms: chat.last_event_at_ms,
        turn_started_at_ms: chat.turn_started_at_ms,
        permission_tool,
        question,
        retry,
        running_tools,
        background_subagents: &chat.background_subagents,
        background_processes: &chat.background_processes,
        streaming_thinking_len: chat.streaming_thinking_len,
        streaming_content_len: chat.streaming_content_len,
    };
    let act = derive_activity(&source, now_ms)?;
    let elapsed_ms = act.since_ms.map(|ms| (now_ms - ms).max(0));
    let quiet = act.kind == ActivityKind::Quiet
        || (act.kind == ActivityKind::Background && !act.label.starts_with("Waiting on "));

    let ids: Vec<String> = match act.kind {
        ActivityKind::Tool => chat
            .running_tools
            .iter()
            .map(|t| t.call_id.clone())
            .collect(),
        ActivityKind::Background => chat
            .background_processes
            .iter()
            .map(|p| p.id.clone())
            .collect(),
        _ => Vec::new(),
    };
    let expandable = !read_only && !ids.is_empty();
    let details_open = expandable
        && ids
            .iter()
            .any(|id| chat.activity_details_open_for.contains(id));

    let line_key = if act.kind == ActivityKind::Compacting {
        "activity-compaction"
    } else {
        "activity-line"
    };
    let line = build_line(
        session,
        theme,
        &act,
        line_key,
        elapsed_ms,
        quiet,
        expandable,
        details_open,
        narrow,
        reduced_motion,
        ids,
    );
    let button = narrow && (expandable || act.kind == ActivityKind::Compacting);
    let line_top = if button { BUTTON_TOP } else { LINE_TOP };
    let mut block = chat::column(narrow)
        .pb(if details_open { space::M } else { LINE_BOTTOM })
        .child(line.pt(line_top));
    if details_open {
        block = block.child(details_drawer(
            s, chat, session, theme, act.kind, narrow, now_ms,
        ));
    }
    Some(row().w_full().justify_center().child(block))
}

#[allow(clippy::too_many_arguments)]
fn build_line(
    session: &str,
    theme: &Theme,
    act: &Activity,
    line_key: &'static str,
    elapsed_ms: Option<i64>,
    quiet: bool,
    expandable: bool,
    details_open: bool,
    narrow: bool,
    reduced_motion: bool,
    ids: Vec<String>,
) -> El {
    let spec = |aria_label| kit::ActivityLine {
        key: line_key,
        label: &act.label,
        detail: act.detail.as_deref(),
        elapsed_ms,
        tokens: act.tokens,
        active: !quiet,
        reduced_motion,
        expandable,
        expanded: details_open,
        aria_label,
        touch: narrow,
    };
    match act.kind {
        ActivityKind::Compacting => {
            let open_sid = session.to_owned();
            kit::activity_line(
                theme,
                spec(Some("Inspect live compaction")),
                Some(move |s: &mut State| {
                    s.open_compaction_live_from(&open_sid, Some("activity-compaction"))
                }),
            )
        }
        ActivityKind::Tool | ActivityKind::Background if expandable => {
            let toggle_sid = session.to_owned();
            kit::activity_line(
                theme,
                spec(Some(&act.label)),
                Some(move |s: &mut State, tx: &mut Tx| {
                    if let Some(c) = s.chats.get_mut(&toggle_sid) {
                        if details_open {
                            c.activity_details_open_for.clear();
                        } else {
                            c.activity_details_open_for = ids.clone();
                            tx.scroll_into_view("activity-details");
                        }
                    }
                }),
            )
        }
        _ => kit::activity_line(theme, spec(None), None::<fn(&mut State)>),
    }
}

fn details_drawer(
    s: &State,
    chat: &Chat,
    session: &str,
    theme: &Theme,
    kind: ActivityKind,
    narrow: bool,
    now_ms: i64,
) -> El {
    let mut details = col()
        .key("activity-details")
        .w_full()
        .pl(space::L)
        .pt(space::XS + 2.0)
        .gap(space::S)
        .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
        .on_mount(|_: &mut State, tx: &mut Tx| {
            tx.scroll_into_view("activity-details");
        });
    if kind == ActivityKind::Background {
        for proc in &chat.background_processes {
            let mut head = row().gap(space::S).center_y().child(
                text("Command")
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.faint),
            );
            if let Some(started) = proc.started_at_ms {
                head = head.child(
                    text(kit::format_duration((now_ms - started).max(0)))
                        .font(theme.text(size::TINY, 400.0))
                        .font_features([(*b"tnum", 1)])
                        .color(theme.faint),
                );
            }
            let command = proc.command.clone();
            let copy = copy::button(
                s,
                theme,
                &format!("copy-proc-{}", proc.id),
                "Copy command",
                narrow,
                move |_| command.clone(),
            );
            head = head.child(el().grow(1.0)).child(copy);
            let cmd_key = format!("activity-proc-{}", proc.id);
            let open_sid = session.to_owned();
            let open_pid = proc.id.clone();
            let opener = cmd_key.clone();
            let cmd = kit::focusable(row(), theme)
                .key(cmd_key)
                .w_full()
                .px(space::XS)
                .py(2.0)
                .radius(kit::radius::S)
                .hover_fill(theme.fg.alpha(0.05))
                .role("button")
                .label(format!("{}, open log", proc.command))
                .on_press(move |s: &mut State| {
                    s.open_process_log(&open_sid, &open_pid, Some(opener.clone()));
                })
                .child(
                    text(format!("$ {}", proc.command))
                        .font(theme.mono(size::TINY))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                );
            details = details.child(col().w_full().gap(2.0).hover_group().child(head).child(cmd));
        }
        return details;
    }
    let several = chat.running_tools.len() > 1;
    for tool in &chat.running_tools {
        let name = display_name(&tool.name);
        let (label, value, body) = match command_of(tool) {
            Some(cmd) => ("Copy command".to_owned(), cmd.clone(), format!("$ {cmd}")),
            None => {
                let arguments = pretty_json(&tool.args);
                let label = format!("Copy {} arguments", tool.name);
                (label, arguments.clone(), arguments)
            }
        };
        let mut head = row().gap(space::S).center_y().child(
            text(name)
                .font(theme.text(size::TINY, 500.0))
                .color(theme.faint),
        );
        if several && let Some(started) = tool.started_at_ms {
            head = head.child(
                text(kit::format_duration((now_ms - started).max(0)))
                    .font(theme.text(size::TINY, 400.0))
                    .font_features([(*b"tnum", 1)])
                    .color(theme.faint),
            );
        }
        let copy = copy::button(
            s,
            theme,
            &format!("copy-act-{}", tool.call_id),
            &label,
            narrow,
            move |_| value.clone(),
        );
        head = head.child(el().grow(1.0)).child(copy);
        details = details.child(
            col().w_full().gap(2.0).hover_group().child(head).child(
                text(body)
                    .font(theme.mono(size::TINY))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            ),
        );
    }
    details
}
