//! A tool call's row, and what it shows when opened.

use rune::{El, Icon, col};
use serde_json::Value;

use crate::model::tool_label::{ToolLineIcon, tool_line_label};
use crate::model::types::ToolCall;
use crate::ui::State;
use crate::ui::kit::{self, QuietLine, Theme, icons, space};

/// Most of a tool's input or output an opened card draws.
const BLOCK_LINES: usize = 40;
const BLOCK_CHARS: usize = 4000;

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

fn tool_icon(kind: ToolLineIcon) -> &'static Icon {
    match kind {
        ToolLineIcon::Read => &icons::EYE,
        ToolLineIcon::Search => &icons::SEARCH,
        ToolLineIcon::List => &icons::FOLDER,
        ToolLineIcon::Shell => &icons::TERMINAL,
        ToolLineIcon::Edit => &icons::PENCIL,
        ToolLineIcon::Web => &icons::GLOBE,
        ToolLineIcon::Mcp => &icons::PLUG,
        ToolLineIcon::Subagent => &icons::BOT,
        ToolLineIcon::Todo => &icons::LIST_CHECKS,
        ToolLineIcon::Other => &icons::WRENCH,
    }
}

/// A tool call's input as readable text: the command alone, or one `name: value` per argument.
fn input_text(arguments: &Value) -> String {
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

fn block(theme: &Theme, label: &str, body: &str, color: rune::Color) -> El {
    let (shown, cut) = fold(body, BLOCK_LINES, BLOCK_CHARS);
    let total = body.lines().count();
    let label = if cut && total > BLOCK_LINES {
        format!("{label} · first {BLOCK_LINES} of {total} lines")
    } else {
        label.to_owned()
    };
    kit::code_block(theme, &label, &shown, color)
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    s: &State,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    running: bool,
    open: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    if let Some(card) = super::diff::try_view(s, theme, key, call, running, narrow, reduced_motion)
    {
        return card;
    }
    let process = s.chat().and_then(|c| c.process_by_call.get(&call.id));
    let process_open = s.chat_id().and_then(|sid| {
        let pid = s
            .chat()?
            .processes
            .list
            .iter()
            .find(|p| p.tool_call_id.as_deref() == Some(call.id.as_str()))?
            .id
            .clone();
        Some((sid, pid))
    });
    let base = quiet_row(
        theme,
        key,
        call,
        running,
        open,
        narrow,
        reduced_motion,
        process,
        process_open,
    );
    if let Some(path) =
        crate::model::attachments::tool_preview_path(&call.tool_name, call.result.as_deref())
        && let Some(session_id) = s.chat_id()
    {
        let max_w = if narrow { 340.0 } else { 732.0 };
        return col()
            .w_full()
            .gap(space::S)
            .child(base)
            .child(super::pictures::reply_image(
                s,
                theme,
                &session_id,
                &path,
                "",
                max_w,
                reduced_motion,
            ));
    }
    base
}

/// Renders one non-diff tool call as a quiet line (shared with `tool_group`).
#[allow(clippy::too_many_arguments)]
pub fn quiet_row(
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    running: bool,
    open: bool,
    narrow: bool,
    reduced_motion: bool,
    process: Option<&(String, Option<i64>)>,
    process_open: Option<(String, String)>,
) -> El {
    let is_running = running && call.result.is_none() && !call.is_error;
    let status_label = if call.is_error {
        "Failed"
    } else if call.result.is_some() {
        "Done"
    } else if is_running {
        "Running"
    } else {
        "No result"
    };
    let line = tool_line_label(call, running);
    let details = open.then(|| {
        let mut details = col().w_full().gap(space::M);
        let input = input_text(&call.arguments);
        if !input.is_empty() {
            details = details.child(block(theme, "Input", &input, theme.chat_fg));
        }
        details.child(match call.result.as_deref() {
            Some(result) if !result.trim().is_empty() => {
                let (label, color) = if call.is_error {
                    ("Error", theme.danger)
                } else {
                    ("Output", theme.muted)
                };
                block(theme, label, result, color)
            }
            Some(_) => block(theme, "Output", "(empty)", theme.faint),
            None if is_running => block(theme, "Output", "Still running.", theme.faint),
            None => block(theme, "Output", "No result was recorded.", theme.faint),
        })
    });
    let row_key = key.to_owned();
    // Spoken in full even where the chip itself is short.
    let trailing_label = process.map(|(status, _)| super::process_chip::label(status, false));
    let trailing = process.map(|(status, exit_code)| {
        super::process_chip::view_pressable(
            theme,
            key,
            status,
            *exit_code,
            narrow,
            reduced_motion,
            process_open,
        )
    });
    QuietLine {
        key,
        icon: tool_icon(line.icon),
        verb: &line.verb,
        target: &line.target,
        mono: line.mono,
        running: is_running,
        failed: call.is_error,
        status_label,
        open,
        reduced_motion,
        trailing,
        trailing_label: trailing_label.as_deref(),
    }
    .build(
        theme,
        move |s: &mut State, tx: &mut rune::Tx| {
            tx.keep_on_screen(format!("line-{row_key}"));
            s.toggle(&row_key);
        },
        details,
    )
}
