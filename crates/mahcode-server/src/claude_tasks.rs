//! Claude Code background Bash shell detection and registration.
//!
//! A Bash call with `run_in_background: true` emits a tool result like:
//!
//! ```text
//! Command running in background with ID: bt1vfoklo. Output is being written to:
//! /private/tmp/claude-501/-Users-nc-work-llm-trading/f199aa2f-2db5-4c8a-8545-aa6d9fb7cd91/tasks/bt1vfoklo.output. You will be notified when it completes.
//! ```
//!
//! Claude Code then reports completion through its system stream:
//! `{"type":"system","subtype":"task_notification","tool_use_id":"<bash call id>",
//! "status":"completed"|"failed"|"killed","summary":"..."}`.
//!
//! This module parses those strings, registers matching shells in the
//! [`ProcessRegistry`] (via [`ProcessHost`]), and finishes them from the
//! notification so the registry stays in sync with the Claude stream.

use std::path::PathBuf;

use mahcode_core::{BackgroundProcess, ProcessEngine, ProcessHost, ProcessStatus, SessionId};
use serde_json::Value;

/// A background Bash shell announced in a tool result.
pub struct ShellNotice {
    /// Claude's shell id, e.g. `bt1vfoklo`.
    pub shell_id: String,
    /// Output file path Claude writes to.
    pub output_path: PathBuf,
}

/// First whitespace-delimited token of `s`, with a trailing period stripped.
fn first_token(s: &str) -> &str {
    s.split(|c: char| c.is_whitespace()).next().unwrap_or("")
}

/// Parse a background shell notice out of a tool result text.
///
/// The notice must appear at the start of the tool result (leading
/// whitespace allowed): foreground output that merely quotes the notice
/// (e.g. `cat`/`grep` over this file or docs) must not register a phantom
/// background process that never receives a completion notification.
/// The shell id must be non-empty ASCII alphanumerics, `_` or `-`.
///
/// Returns `None` when the text does not announce a background shell.
pub fn parse_background_shell(text: &str) -> Option<ShellNotice> {
    let rest = text
        .trim_start()
        .strip_prefix("Command running in background with ID: ")?;
    let shell_id = rest
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if shell_id.is_empty()
        || !shell_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }

    let output_path = text
        .find("Output is being written to: ")
        .map(|i| &text[i + "Output is being written to: ".len()..])
        .map(first_token)
        .map(|p| p.trim_end_matches('.'))
        .map(PathBuf::from)
        .unwrap_or_default();

    Some(ShellNotice { shell_id, output_path })
}

/// Parse an exit code from a task notification summary like
/// `Background command "..." completed (exit code 0)`.
///
/// Returns `None` when the summary carries no `exit code N`.
pub fn parse_exit_code(summary: &str) -> Option<i32> {
    let marker = "exit code ";
    let pos = summary.find(marker)?;
    let after = &summary[pos + marker.len()..];
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i32>().ok()
}

/// Stable process id for a Claude Code background shell, e.g. `cc-bt1vfoklo`.
///
/// Unique across sessions (the shell id is reused by Claude across
/// conversations, so namespace it) and stable across restarts of the same
/// shell.
pub fn process_id_for(shell_id: &str) -> String {
    format!("cc-{shell_id}")
}

/// Register a Claude Code background shell announced in a tool result, when it
/// is not already tracked.
///
/// `command` is taken from `args.command`, falling back to `args.description`.
/// `log_path` is the shell's output path and `tool_call_id` is `call_id`.
///
/// Returns the registered record, or `None` when the output does not announce
/// a shell or the process is already present.
pub fn register_from_tool_result(
    host: &dyn ProcessHost,
    session_id: SessionId,
    call_id: &str,
    args: &Value,
    result_text: &str,
) -> Option<BackgroundProcess> {
    let notice = parse_background_shell(result_text)?;
    let id = process_id_for(&notice.shell_id);
    if host.get(&id).is_some() {
        return None;
    }
    let command = args
        .get("command")
        .and_then(Value::as_str)
        .or_else(|| args.get("description").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_default();
    let mut process = BackgroundProcess::new(id, session_id, ProcessEngine::ClaudeCode, command);
    process.log_path = notice.output_path;
    process.tool_call_id = Some(call_id.to_string());
    let registered = host.register(process).ok()?;
    host.watch_log(&registered.id);
    Some(registered)
}

/// Apply a task notification for `call_id` to the registry.
///
/// Finds the running process whose `tool_call_id == call_id` (by scanning
/// `host.list(session_id)`) and finishes it:
/// - `completed` / `failed` → `Exited`, with the exit code parsed from
///   `summary` when present (`None` otherwise);
/// - `killed` / `stopped` → `Killed` with no exit code;
/// - anything else → `Exited` with the parsed exit code, if any.
///
/// Returns `true` when a matching process was found (it is then consumed
/// here, never passed on to the subagent path).
pub fn finish_from_notification(
    host: &dyn ProcessHost,
    session_id: SessionId,
    call_id: &str,
    status_str: &str,
    summary: Option<&str>,
) -> bool {
    let id = host
        .list(session_id)
        .iter()
        .find(|process| process.tool_call_id.as_deref() == Some(call_id))
        .map(|process| process.id.clone());
    let Some(id) = id else {
        return false;
    };
    // A matched shell is always consumed here (never handed to the subagent
    // path), even for an unexpected status or a duplicate notification.
    match status_str {
        "killed" | "stopped" => {
            host.finish(&id, ProcessStatus::Killed, None);
        }
        _ => {
            host.finish(&id, ProcessStatus::Exited, summary.and_then(parse_exit_code));
        }
    }
    true
}

#[cfg(test)]
#[path = "claude_tasks_tests.rs"]
mod claude_tasks_tests;
