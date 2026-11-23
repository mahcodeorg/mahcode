//! Compact title summaries and inline screenshot previews for `browser_*` and
//! image-returning tool cards.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;

use super::{ToolCardState, ToolCardWidget, single_line, tool_card_compact};
use crate::theme::TuiTheme;
use crate::widgets::image_preview::{render_attachment_preview, truncate_cells};

const COLLAPSED_MAX_WIDTH: u16 = 50;
const COLLAPSED_MAX_ROWS: u16 = 12;
const EXPANDED_MAX_WIDTH: u16 = 76;
const EXPANDED_MAX_ROWS: u16 = 22;
const MAX_EXPANDED_IMAGES: usize = 8;

/// Builds `(head, detail)` for a `browser_*` tool card's single-line title bar.
pub(super) fn title_parts(state: &ToolCardState) -> (String, String) {
    let name = state.tool_name.as_str();
    let args = &state.arguments;

    let mut detail = match name {
        "browser_navigate" => str_arg(args, "url").unwrap_or_default(),
        "browser_computer" => computer_detail(args),
        "browser_read_page" => read_page_detail(args),
        "browser_find" => str_arg(args, "query").unwrap_or_default(),
        // Privacy: show only the element ref, never the typed form value.
        "browser_form_input" => str_arg(args, "ref").unwrap_or_default(),
        "browser_batch" => args
            .get("actions")
            .and_then(Value::as_array)
            .map(|actions| {
                let n = actions.len();
                let unit = if n == 1 { "action" } else { "actions" };
                format!("{n} {unit}")
            })
            .unwrap_or_default(),
        "browser_tabs_close" => args
            .get("tabId")
            .and_then(format_number)
            .map(|id| format!("tab {id}"))
            .unwrap_or_default(),
        "browser_resize_window" => match (
            args.get("width").and_then(format_number),
            args.get("height").and_then(format_number),
        ) {
            (Some(w), Some(h)) => format!("{w}×{h}"),
            _ => tool_card_compact::summarize_generic_args(name, args),
        },
        "browser_file_upload" => file_upload_detail(args),
        "browser_select" => args
            .get("pid")
            .and_then(format_number)
            .map(|pid| format!("pid {pid}"))
            .unwrap_or_default(),
        _ => tool_card_compact::summarize_generic_args(name, args),
    };

    append_image_count_suffix(&mut detail, state.images.len());
    (name.to_string(), detail)
}

/// Appends the compact collapsed screenshot preview (first image + overflow note).
pub(super) fn render_collapsed_previews(
    state: &ToolCardState,
    theme: &TuiTheme,
    width: u16,
    lines: &mut Vec<Line<'static>>,
) {
    if state.images.is_empty() || width == 0 {
        return;
    }
    let preview_w = width.min(COLLAPSED_MAX_WIDTH);
    let label = preview_label(state, 0, state.images.len());
    lines.extend(render_attachment_preview(
        &state.images[0],
        label.as_deref(),
        preview_w,
        COLLAPSED_MAX_ROWS,
        theme.border,
        theme.text_muted,
    ));
    if state.images.len() > 1 {
        let extra = state.images.len() - 1;
        let unit = if extra == 1 {
            "screenshot"
        } else {
            "screenshots"
        };
        let note = truncate_cells(
            &format!("... (+{extra} more {unit}; click to expand)"),
            usize::from(width),
        );
        lines.push(Line::from(Span::styled(
            note,
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::DIM),
        )));
    }
}

/// Appends expanded screenshot previews (up to 8 images at larger bounds).
pub(super) fn render_expanded_previews(
    state: &ToolCardState,
    theme: &TuiTheme,
    width: u16,
    lines: &mut Vec<Line<'static>>,
) {
    if state.images.is_empty() || width == 0 {
        return;
    }
    let preview_w = width.min(EXPANDED_MAX_WIDTH);
    let total = state.images.len();
    let shown = total.min(MAX_EXPANDED_IMAGES);
    for (idx, attachment) in state.images.iter().take(shown).enumerate() {
        let label = preview_label(state, idx, total);
        lines.extend(render_attachment_preview(
            attachment,
            label.as_deref(),
            preview_w,
            EXPANDED_MAX_ROWS,
            theme.border,
            theme.text_muted,
        ));
    }
    if total > MAX_EXPANDED_IMAGES {
        let omitted = total - MAX_EXPANDED_IMAGES;
        let unit = if omitted == 1 {
            "screenshot"
        } else {
            "screenshots"
        };
        let note = truncate_cells(
            &format!("... (+{omitted} more {unit} omitted)"),
            usize::from(width),
        );
        lines.push(Line::from(Span::styled(
            note,
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::DIM),
        )));
    }
}

/// Renders an expanded `browser_*` tool card: larger screenshot previews (if any)
/// followed by structured call arguments and output.
pub(super) fn render_expanded(
    widget: &ToolCardWidget<'_>,
    lines: &mut Vec<Line<'static>>,
    width: u16,
) {
    render_expanded_previews(widget.state, widget.theme, width, lines);
    widget.render_call_details(lines, width);
}

fn preview_label(state: &ToolCardState, index: usize, total: usize) -> Option<String> {
    if total > 1 {
        return Some(format!("screenshot {}/{total}", index + 1));
    }
    if state.tool_name == "browser_computer"
        && state.arguments.get("action").and_then(Value::as_str) == Some("zoom")
    {
        return Some("zoom".to_string());
    }
    None
}

fn append_image_count_suffix(detail: &mut String, count: usize) {
    if count == 1 {
        let lower = detail.to_ascii_lowercase();
        if !lower.contains("screenshot") && !lower.contains("zoom") {
            if detail.is_empty() {
                detail.push_str("screenshot");
            } else {
                detail.push_str(" · screenshot");
            }
        }
    } else if count > 1 {
        if detail.is_empty() {
            detail.push_str(&format!("{count} screenshots"));
        } else {
            detail.push_str(&format!(" · {count} screenshots"));
        }
    }
}

fn computer_detail(args: &Value) -> String {
    let Some(action) = args.get("action").and_then(Value::as_str) else {
        return tool_card_compact::summarize_generic_args("browser_computer", args);
    };
    match action {
        "screenshot" => "screenshot".to_string(),
        "zoom" => format_region(args.get("region"))
            .map(|r| format!("zoom {r}"))
            .unwrap_or_else(|| "zoom".to_string()),
        "left_click" | "right_click" | "double_click" | "triple_click" | "hover" => {
            let target = str_arg(args, "ref").or_else(|| format_coord(args.get("coordinate")));
            match target {
                Some(t) => format!("{action} {t}"),
                None => action.to_string(),
            }
        }
        "left_click_drag" => match (
            format_coord(args.get("start_coordinate")),
            format_coord(args.get("coordinate")),
        ) {
            (Some(start), Some(end)) => format!("drag {start} → {end}"),
            (Some(start), None) => format!("drag {start}"),
            (None, Some(end)) => format!("drag → {end}"),
            (None, None) => "drag".to_string(),
        },
        // Privacy: avoid echoing potentially sensitive typed text in collapsed titles.
        "type" => match args.get("text").and_then(Value::as_str) {
            Some(text) => {
                let n = text.chars().count();
                let unit = if n == 1 { "char" } else { "chars" };
                format!("type {n} {unit}")
            }
            None => "type".to_string(),
        },
        "key" => str_arg(args, "text")
            .map(|k| format!("key {k}"))
            .unwrap_or_else(|| "key".to_string()),
        "scroll" => str_arg(args, "scroll_direction")
            .map(|d| format!("scroll {d}"))
            .unwrap_or_else(|| "scroll".to_string()),
        "scroll_to" => str_arg(args, "ref")
            .map(|r| format!("scroll_to {r}"))
            .unwrap_or_else(|| "scroll_to".to_string()),
        "wait" => args
            .get("duration")
            .and_then(format_number)
            .map(|d| format!("wait {d}s"))
            .unwrap_or_else(|| "wait".to_string()),
        other => single_line(other),
    }
}

fn read_page_detail(args: &Value) -> String {
    let filter = str_arg(args, "filter");
    let ref_id = str_arg(args, "ref_id");
    match (filter, ref_id) {
        (Some(f), Some(r)) => format!("{f} · {r}"),
        (Some(f), None) => f,
        (None, Some(r)) => r,
        (None, None) => String::new(),
    }
}

fn file_upload_detail(args: &Value) -> String {
    let target = str_arg(args, "ref");
    let count = args.get("paths").and_then(Value::as_array).map(Vec::len);
    match (target, count) {
        (Some(r), Some(n)) => {
            let unit = if n == 1 { "file" } else { "files" };
            format!("{r} ({n} {unit})")
        }
        (Some(r), None) => r,
        (None, Some(n)) => {
            let unit = if n == 1 { "file" } else { "files" };
            format!("{n} {unit}")
        }
        (None, None) => String::new(),
    }
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(single_line)
        .filter(|s| !s.is_empty())
}

fn format_number(val: &Value) -> Option<String> {
    if let Some(i) = val.as_i64() {
        return Some(i.to_string());
    }
    if let Some(u) = val.as_u64() {
        return Some(u.to_string());
    }
    let f = val.as_f64()?;
    if !f.is_finite() {
        return None;
    }
    if f.fract() == 0.0 && f >= i64::MIN as f64 && f <= i64::MAX as f64 {
        Some(format!("{}", f as i64))
    } else {
        Some(format!("{f}"))
    }
}

fn format_coord(val: Option<&Value>) -> Option<String> {
    let arr = val?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let x = format_number(&arr[0])?;
    let y = format_number(&arr[1])?;
    Some(format!("{x},{y}"))
}

fn format_region(val: Option<&Value>) -> Option<String> {
    let arr = val?.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let x0 = format_number(&arr[0])?;
    let y0 = format_number(&arr[1])?;
    let x1 = format_number(&arr[2])?;
    let y1 = format_number(&arr[3])?;
    Some(format!("{x0},{y0},{x1},{y1}"))
}

#[cfg(test)]
#[path = "tool_card_browser_tests.rs"]
mod tests;
