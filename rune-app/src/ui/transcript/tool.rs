//! A tool call's row, and what it shows when opened.

use crate::model::activity_args::{command_of_value, pretty_json};
use crate::model::tool_label::{ToolLineIcon, tool_line_label};
use crate::model::types::ToolCall;
use crate::ui::kit::{self, QuietLine, Theme, icons, space};
use crate::ui::{State, copy};
use rune::{El, Icon, col};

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

/// One labelled block of an opened call, with the button that copies it whole.
struct Section<'a> {
    s: &'a State,
    theme: &'a Theme,
    key: &'a str,
    narrow: bool,
}

impl Section<'_> {
    /// `part` tells the block's button from its neighbour's; `value` is what it copies, and no
    /// button is drawn without one.
    fn draw(
        &self,
        part: &str,
        label: &str,
        body: &str,
        color: rune::Color,
        value: Option<String>,
    ) -> El {
        let button = value.map(|value| {
            copy::button(
                self.s,
                self.theme,
                &format!("copy-{part}-{}", self.key),
                &format!("Copy {}", label.to_lowercase()),
                self.narrow,
                move |_| value.clone(),
            )
        });
        block(self.theme, label, body, color, button)
    }
}

fn block(theme: &Theme, label: &str, body: &str, color: rune::Color, action: Option<El>) -> El {
    let (shown, cut) = fold(body, BLOCK_LINES, BLOCK_CHARS);
    let total = body.lines().count();
    let label = if cut && total > BLOCK_LINES {
        format!("{label} · first {BLOCK_LINES} of {total} lines")
    } else {
        label.to_owned()
    };
    kit::code_block_with(theme, &label, &shown, color, action)
}

#[allow(clippy::too_many_arguments)]
pub fn view_in(
    s: &State,
    session_id: &str,
    overlay_depth: Option<usize>,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    running: bool,
    open: bool,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    if let Some(card) = super::diff::try_view(
        s,
        overlay_depth.map(|_| session_id),
        theme,
        key,
        call,
        running,
        narrow,
        reduced_motion,
    ) {
        return card;
    }
    if crate::model::tool_label::is_subagent_tool_name(&call.tool_name) {
        let resolved = s
            .transcript_chat(session_id, overlay_depth.is_some())
            .and_then(|c| c.resolved_subagents.get(&call.id));
        return super::subagent_row::view_subagent(
            s,
            overlay_depth,
            theme,
            key,
            call,
            resolved,
            running,
            open,
            narrow,
            reduced_motion,
        );
    }
    if crate::model::tool_label::is_create_session_tool(&call.tool_name) {
        return super::subagent_row::view_attached(
            s,
            overlay_depth,
            theme,
            key,
            call,
            running,
            open,
            narrow,
            reduced_motion,
        );
    }
    let chat = s.transcript_chat(session_id, overlay_depth.is_some());
    let process = chat.and_then(|c| c.process_by_call.get(&call.id));
    let process_open = chat.and_then(|chat| {
        let pid = chat
            .processes
            .list
            .iter()
            .find(|p| p.tool_call_id.as_deref() == Some(call.id.as_str()))?
            .id
            .clone();
        Some((session_id.to_owned(), pid))
    });
    let base = quiet_row(
        s,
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
    {
        let max_w = if narrow { 340.0 } else { 732.0 };
        return col()
            .w_full()
            .gap(space::S)
            .child(base)
            .child(super::pictures::reply_image(
                s,
                theme,
                session_id,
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
    s: &State,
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
    let command = command_of_value(&call.tool_name, &call.arguments);
    let details =
        open.then(|| call_details(s, theme, key, call, command.as_deref(), is_running, narrow));
    let action = command.map(|command| {
        copy::button(
            s,
            theme,
            &format!("copy-line-{key}"),
            "Copy command",
            narrow,
            move |_| command.clone(),
        )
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
        action,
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

pub(super) fn call_details(
    s: &State,
    theme: &Theme,
    key: &str,
    call: &ToolCall,
    command: Option<&str>,
    is_running: bool,
    narrow: bool,
) -> El {
    let section = Section {
        s,
        theme,
        key,
        narrow,
    };
    let mut details = col().w_full().gap(space::M);
    if let Some(command) = command {
        details = details.child(section.draw(
            "cmd",
            "Command",
            &format!("$ {command}"),
            theme.chat_fg,
            Some(command.to_owned()),
        ));
    } else if !call.arguments.is_null() {
        let arguments = pretty_json(&call.arguments);
        details = details.child(section.draw(
            "args",
            &format!("{} arguments", call.tool_name),
            &arguments,
            theme.chat_fg,
            Some(arguments.clone()),
        ));
    }
    details.child(match call.result.as_deref() {
        Some(result) => {
            let (label, color) = if call.is_error {
                ("Error", theme.danger)
            } else {
                ("Output", theme.muted)
            };
            let shown = if result.is_empty() { "(empty)" } else { result };
            section.draw("out", label, shown, color, Some(shown.to_owned()))
        }
        None if is_running => section.draw("out", "Output", "Still running.", theme.faint, None),
        None => section.draw(
            "out",
            "Output",
            "No result was recorded.",
            theme.faint,
            None,
        ),
    })
}
