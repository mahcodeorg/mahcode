//! A tool call's row, and what it shows when opened.

use rune::{El, col};
use serde_json::Value;

use crate::model::transcript::tool_line;
use crate::model::types::ToolCall;
use crate::ui::State;
use crate::ui::kit::{self, Disclosure, Theme, space};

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

fn duration(ms: u64) -> String {
    match ms {
        0..1000 => format!("{ms} ms"),
        1000..60_000 => format!("{:.1} s", ms as f64 / 1000.0),
        _ => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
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
    let mark = if call.is_error {
        (theme.danger, "Failed")
    } else if call.result.is_some() {
        (theme.success, "Done")
    } else if running {
        (theme.working, "Running")
    } else {
        (theme.faint, "No result")
    };
    let line = tool_line(call);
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
            None if running => block(theme, "Output", "Still running.", theme.faint),
            None => block(theme, "Output", "No result was recorded.", theme.faint),
        })
    });
    let row_key = key.to_owned();
    Disclosure {
        key,
        mark,
        title: &line.name,
        tag: &line.server,
        brief: &line.brief,
        trailing: call.duration_ms.filter(|ms| *ms >= 1000).map(duration),
        open,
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
