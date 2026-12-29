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
    quiet_row(s, theme, key, call, running, open, reduced_motion)
}

/// Renders one non-diff tool call as a quiet line (shared with `tool_group`).
pub fn quiet_row(
    s: &State,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    running: bool,
    open: bool,
    reduced_motion: bool,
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
    let show_chevron =
        open || s.hovered_line.as_deref() == Some(key) || s.focused_line.as_deref() == Some(key);
    let row_key = key.to_owned();
    let hover_key = key.to_owned();
    let focus_key = key.to_owned();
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
        show_chevron,
        reduced_motion,
    }
    .build(
        theme,
        move |s: &mut State, tx: &mut rune::Tx| {
            tx.keep_on_screen(format!("line-{row_key}"));
            s.toggle(&row_key);
        },
        move |s: &mut State, hovered, _| {
            if hovered {
                s.hovered_line = Some(hover_key.clone());
            } else if s.hovered_line.as_deref() == Some(hover_key.as_str()) {
                s.hovered_line = None;
            }
        },
        move |s: &mut State, focused, _| {
            if focused {
                s.focused_line = Some(focus_key.clone());
            } else if s.focused_line.as_deref() == Some(focus_key.as_str()) {
                s.focused_line = None;
            }
        },
        details,
    )
}
