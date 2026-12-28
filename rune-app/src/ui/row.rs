//! One transcript row.

use chrono::NaiveDate;
use rune::{Color, Cursor, El, col, el, row, text};
use rune_kit::Markdown;
use serde_json::Value;

use super::{State, Theme, chat, time, widgets};
use crate::model::transcript::{Origin, Row, RowKind, tool_brief, tool_line};
use crate::model::types::ToolCall;

/// Lines of a long incoming message shown before it is opened.
const FOLD_LINES: usize = 6;
const FOLD_CHARS: usize = 420;
/// Most of a tool's input or output an opened card draws.
const BLOCK_LINES: usize = 40;
const BLOCK_CHARS: usize = 4000;

pub fn view(s: &State, r: &Row, theme: &Theme, narrow: bool, today: NaiveDate) -> El {
    let open = s.expanded.contains(&r.key);
    let (top, body) = match &r.kind {
        RowKind::Day(stamp) => (14.0, day(theme, &time::day_label(stamp, today))),
        RowKind::User { text, at } => (18.0, user(theme, text, at)),
        RowKind::Incoming { origin, text, at } => {
            (18.0, incoming(theme, &r.key, origin, text, at, open))
        }
        RowKind::Reply { text } => (14.0, markdown(theme, &r.key, text)),
        RowKind::Thinking { text } => (10.0, thinking(theme, &r.key, text, open)),
        RowKind::Tool(call) => (6.0, tool(theme, &r.key, call, open)),
        RowKind::Compaction { summary } => (20.0, compaction(theme, &r.key, summary, open)),
        RowKind::Note {
            title,
            text,
            failed,
        } => (14.0, note(theme, &r.key, title, text, *failed, open)),
    };
    col()
        .w_full()
        .items_center()
        .pt(top)
        .child(chat::column(narrow).child(body))
}

fn markdown(theme: &Theme, key: &str, source: &str) -> El {
    col().w_full().selectable(true).child(
        Markdown::new(source)
            .render(&theme.markdown)
            .key(format!("md-{key}"))
            .w_full(),
    )
}

fn day(theme: &Theme, label: &str) -> El {
    row().w_full().justify_center().py(4.0).child(
        text(label.to_owned())
            .font(theme.text(11.5, 600.0))
            .color(theme.faint),
    )
}

fn stamp(theme: &Theme, at: &str) -> El {
    text(time::clock(at))
        .font(theme.text(11.0, 400.0))
        .color(theme.faint)
}

fn user(theme: &Theme, message: &str, at: &str) -> El {
    let bubble = col()
        .max_w_full()
        .px(14.0)
        .py(10.0)
        .radius(16.0)
        .fill(theme.user_surface)
        .border(1.0, theme.user_border)
        .child(
            text(message.to_owned())
                .font(theme.kit.ty.body)
                .color(theme.fg)
                .wrap()
                .selectable(true),
        );
    col()
        .w_full()
        .items_end()
        .gap(4.0)
        .pl(48.0)
        .child(bubble)
        .child(stamp(theme, at))
}

/// The first lines of a long text, and whether anything was left out.
pub fn fold(source: &str, lines: usize, chars: usize) -> (String, bool) {
    let mut out: String = source.lines().take(lines).collect::<Vec<_>>().join("\n");
    if out.chars().count() > chars {
        out = out.chars().take(chars).collect();
    }
    let cut = out.len() < source.trim_end().len();
    if cut {
        out.push('…');
    }
    (out, cut)
}

/// Drops or closes the markers a cut left open, so a preview shows no stray syntax.
pub fn close_markdown(mut s: String) -> String {
    if s.matches("```").count() % 2 == 1 {
        s.push_str("\n```");
        return s;
    }
    for marker in ["**", "`"] {
        if s.matches(marker).count() % 2 == 1
            && let Some(at) = s.rfind(marker)
        {
            s.replace_range(at..at + marker.len(), "");
        }
    }
    s
}

fn link(theme: &Theme, key: &str, label: &str) -> El {
    let owned = key.to_owned();
    row()
        .key(format!("more-{key}"))
        .self_start()
        .role("button")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| s.toggle(&owned))
        .child(
            text(label.to_owned())
                .font(theme.text(12.5, 550.0))
                .color(theme.accent),
        )
}

/// A card with a coloured edge, for what neither the person here nor the bot wrote.
fn card(theme: &Theme, edge: Color, head: El, body: El) -> El {
    row()
        .w_full()
        .radius(12.0)
        .clip_rounded(12.0)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(el().w(3.0).self_stretch().fill(edge))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .px(14.0)
                .py(11.0)
                .gap(7.0)
                .child(head)
                .child(body),
        )
}

fn card_head(theme: &Theme, badge: &str, title: &str, edge: Color, at: &str) -> El {
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(badge.to_owned())
                .font(theme.text(11.5, 650.0))
                .color(edge),
        )
        .child(
            text(title.to_owned())
                .font(theme.text(12.5, 550.0))
                .color(theme.fg)
                .truncate()
                .grow(1.0),
        )
        .child(stamp(theme, at))
}

fn folding_body(theme: &Theme, key: &str, source: &str, open: bool) -> El {
    let (short, cut) = fold(source, FOLD_LINES, FOLD_CHARS);
    if !cut {
        return markdown(theme, key, source);
    }
    let short = close_markdown(short);
    let shown = if open { source } else { &short };
    col()
        .w_full()
        .gap(8.0)
        .child(markdown(theme, key, shown))
        .child(link(
            theme,
            key,
            if open {
                "Show less"
            } else {
                "Show full message"
            },
        ))
}

fn incoming(theme: &Theme, key: &str, origin: &Origin, message: &str, at: &str, open: bool) -> El {
    let (badge, title, edge) = match origin {
        Origin::Session(name) => ("From session", name.as_str(), theme.accent),
        Origin::Mailbox => ("Mailbox", "Another agent", theme.accent),
        Origin::Telegram => ("Telegram", "Sent from a phone", theme.unread),
        Origin::Automation => ("Automation", "Scheduled message", theme.unread),
        Origin::Ping(name) => ("Scheduled ping", name.as_str(), theme.unread),
    };
    card(
        theme,
        edge,
        card_head(theme, badge, title, edge, at),
        folding_body(theme, key, message, open),
    )
}

fn note(theme: &Theme, key: &str, title: &str, body: &str, failed: bool, open: bool) -> El {
    let edge = if failed { theme.danger } else { theme.faint };
    let head = text(title.to_owned())
        .font(theme.text(12.5, 600.0))
        .color(theme.fg)
        .truncate();
    card(theme, edge, head, folding_body(theme, key, body, open))
}

/// The clickable line shared by tool calls and thinking.
fn summary_line(theme: &Theme, key: &str, label: &str) -> El {
    let owned = key.to_owned();
    row()
        .key(format!("line-{key}"))
        .w_full()
        .h(30.0)
        .px(10.0)
        .gap(9.0)
        .center_y()
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| s.toggle(&owned))
        .hover_fill(theme.raised)
}

fn thinking(theme: &Theme, key: &str, body: &str, open: bool) -> El {
    let head = summary_line(theme, key, "Thinking")
        .radius(8.0)
        .child(widgets::chevron(open, theme.faint))
        .child(
            text("Thought")
                .font(theme.text(12.5, 500.0))
                .color(theme.faint),
        )
        .child(
            text(tool_brief(&Value::String(body.to_owned())))
                .font(theme.text(12.5, 400.0))
                .color(theme.faint)
                .truncate()
                .grow(1.0),
        );
    if !open {
        return head;
    }
    let (shown, _) = fold(body, BLOCK_LINES, BLOCK_CHARS);
    col().w_full().child(head).child(
        col().w_full().pl(31.0).pr(10.0).pt(4.0).child(
            text(shown)
                .font(theme.text(13.0, 400.0))
                .color(theme.muted)
                .wrap()
                .selectable(true),
        ),
    )
}

fn duration(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..60_000 => format!("{:.1} s", ms as f64 / 1000.0),
        _ => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
    }
}

/// A tool call's input as readable text: the command alone, or one `name: value` per argument.
pub fn input_text(arguments: &Value) -> String {
    let parsed = match arguments {
        Value::String(s) => serde_json::from_str::<Value>(s)
            .ok()
            .filter(Value::is_object),
        _ => None,
    };
    match parsed.as_ref().unwrap_or(arguments) {
        Value::Object(map) => {
            if map.len() == 1
                && let Some(Value::String(only)) = map.values().next()
            {
                return only.clone();
            }
            map.iter()
                .map(|(k, v)| match v {
                    Value::String(s) => format!("{k}: {s}"),
                    other => format!("{k}: {other}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn block(theme: &Theme, label: &str, body: &str, color: Color) -> El {
    let (shown, cut) = fold(body, BLOCK_LINES, BLOCK_CHARS);
    let total = body.lines().count();
    let label = if cut && total > BLOCK_LINES {
        format!("{label} · first {BLOCK_LINES} of {total} lines")
    } else {
        label.to_owned()
    };
    col()
        .w_full()
        .gap(3.0)
        .child(text(label).font(theme.text(11.0, 600.0)).color(theme.faint))
        .child(
            text(shown)
                .font(theme.mono(12.0))
                .color(color)
                .wrap()
                .selectable(true),
        )
}

fn tool(theme: &Theme, key: &str, call: &ToolCall, open: bool) -> El {
    let (mark, mark_label) = if call.is_error {
        (theme.danger, "Failed")
    } else if call.result.is_none() {
        (theme.working, "No result")
    } else {
        (theme.success, "Done")
    };
    let line = tool_line(call);
    let mut head = summary_line(theme, key, &call.tool_name)
        .child(widgets::dot(mark, 6.0).label(mark_label))
        .child(
            text(line.name)
                .font(theme.mono(12.0))
                .color(theme.fg)
                .max_w(260.0)
                .truncate(),
        );
    if !line.server.is_empty() {
        head = head.child(
            text(line.server)
                .font(theme.text(11.0, 500.0))
                .color(theme.faint),
        );
    }
    head = head.child(
        text(line.brief)
            .font(theme.mono(12.0))
            .color(theme.faint)
            .truncate()
            .grow(1.0),
    );
    if let Some(ms) = call.duration_ms.filter(|ms| *ms >= 1000) {
        head = head.child(
            text(duration(ms))
                .font(theme.text(11.0, 400.0))
                .color(theme.faint),
        );
    }
    let head = head.child(widgets::chevron(open, theme.faint));
    let shell = col()
        .w_full()
        .radius(9.0)
        .clip_rounded(9.0)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(head);
    if !open {
        return shell;
    }
    let input = input_text(&call.arguments);
    let mut details = col()
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline);
    if !input.is_empty() {
        details = details.child(block(theme, "Input", &input, theme.chat_fg));
    }
    details = details.child(match call.result.as_deref() {
        Some(result) if !result.trim().is_empty() => block(
            theme,
            if call.is_error { "Error" } else { "Output" },
            result,
            if call.is_error {
                theme.danger
            } else {
                theme.muted
            },
        ),
        Some(_) => block(theme, "Output", "(empty)", theme.faint),
        None => block(theme, "Output", "No result was recorded.", theme.faint),
    });
    shell.child(details)
}

fn compaction(theme: &Theme, key: &str, summary: &str, open: bool) -> El {
    let rule = || el().h(1.0).grow(1.0).fill(theme.border);
    let owned = key.to_owned();
    let mut label = row()
        .key(format!("line-{key}"))
        .h(28.0)
        .px(12.0)
        .gap(6.0)
        .radius(14.0)
        .center_y()
        .border(1.0, theme.border)
        .child(
            text("Context compacted")
                .font(theme.text(12.0, 550.0))
                .color(theme.muted),
        );
    if !summary.is_empty() {
        label = label
            .role("button")
            .label("Context compacted")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .hover_fill(theme.raised)
            .on_press(move |s: &mut State| s.toggle(&owned))
            .child(widgets::chevron(open, theme.faint));
    }
    let divider = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(rule())
        .child(label)
        .child(rule());
    if !open || summary.is_empty() {
        return divider;
    }
    col().w_full().gap(10.0).child(divider).child(
        col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .radius(12.0)
            .fill(theme.panel)
            .border(1.0, theme.hairline)
            .child(markdown(theme, key, summary)),
    )
}
