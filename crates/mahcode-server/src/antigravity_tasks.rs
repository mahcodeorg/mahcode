//! Antigravity background-task detection and registration.
//!
//! An Antigravity tool whose command outlives its wait emits output like:
//!
//! ```text
//! Tool is running as a background task with task id: <conv>/task-N
//! Task Description: <command>
//! Task logs are available at: file:///…/tasks/task-N.log
//! ```
//!
//! Completion arrives later as a system message:
//!
//! ```text
//! [Message] timestamp=… sender=<conv>/task-N priority=… content=Task id "…"
//! finished with result:\n…Command exited with code 0.\n…
//! ```
//!
//! This module parses those strings, registers matching tasks in the
//! [`ProcessRegistry`] (via [`ProcessHost`]), and applies completions /
//! restart notices so the registry stays in sync with the AG stream.

use std::path::PathBuf;

use mahcode_core::{BackgroundProcess, ProcessEngine, ProcessHost, ProcessStatus, SessionId};

/// A background task announced in a tool's output.
pub struct TaskNotice {
    /// Engine task id, e.g. `<conv>/task-12`.
    pub full_task_id: String,
    /// Display command (description line).
    pub description: String,
    /// Log file path with the `file://` prefix stripped.
    pub log_path: PathBuf,
}

/// A task completion reported by a system message.
pub struct TaskCompletion {
    /// Engine task id, e.g. `<conv>/task-229`.
    pub full_task_id: String,
    /// Exit code, when the completion text carries one.
    pub exit_code: Option<i32>,
}

/// Parse a task notice out of tool output text.
///
/// Returns `None` when the text does not announce a background task.
pub fn parse_task_notice(text: &str) -> Option<TaskNotice> {
    let rest = text
        .find("task id: ")
        .map(|i| &text[i + "task id: ".len()..])?;
    let full_task_id = first_token(rest).to_string();

    let description = text
        .find("Task Description: ")
        .map(|i| &text[i + "Task Description: ".len()..])
        .and_then(|line| line.lines().next())
        .map(|line| line.trim().to_string())
        .unwrap_or_default();

    // The log path follows "Task logs are available at:"; tool output may
    // mention other file:// URLs, so anchor on that label.
    let log_path = text
        .find("Task logs are available at: ")
        .map(|i| &text[i + "Task logs are available at: ".len()..])
        .map(first_token)
        .map(|url| url.strip_prefix("file://").unwrap_or(url))
        .map(PathBuf::from)
        .unwrap_or_default();

    Some(TaskNotice {
        full_task_id,
        description,
        log_path,
    })
}

/// Parse every task completion reported in `text`.
///
/// Only messages carrying `sender=<conv>/task-N` are considered, and the exit
/// code is taken from the first `Command exited with code N` appearing after
/// that sender.
pub fn parse_task_completions(text: &str) -> Vec<TaskCompletion> {
    let mut completions = Vec::new();
    let mut search_from = 0;
    while let Some(pos) = text[search_from..].find("sender=") {
        let abs = search_from + pos;
        let after = &text[abs + "sender=".len()..];
        let full_task_id = first_token(after).to_string();
        if full_task_id.contains('/') && !full_task_id.split('/').next().unwrap_or("").is_empty() {
            // Only look inside this message: stop at the next `sender=`.
            let end = after.find("sender=").map_or(text.len(), |i| abs + "sender=".len() + i);
            let message = &text[abs..end];
            let exit_code = message.find("Command exited with code ").and_then(|i| {
                let after_code = &message[i + "Command exited with code ".len()..];
                let digits: String = after_code
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                digits.parse::<i32>().ok()
            });
            completions.push(TaskCompletion {
                full_task_id,
                exit_code,
            });
        }
        search_from = abs + 1;
    }
    completions
}

/// `true` when `text` carries the AG server-restart notice.
pub fn is_restart_notice(text: &str) -> bool {
    text.contains(
        "[Notice] All your subagents and background tasks have been stopped \
         due to server restart.",
    )
}

/// Stable process id for an AG task, e.g. `agy-062604b3-task-12`.
///
/// Unique across sessions (the conversation prefix differs per session) and
/// stable across restarts of the same task.
pub fn process_id_for(full_task_id: &str) -> String {
    let (conv, task) = full_task_id.split_once('/').unwrap_or((full_task_id, ""));
    let short: String = conv.chars().take(8).collect();
    format!("agy-{short}-{task}")
}

/// First whitespace-delimited token of `s`.
fn first_token(s: &str) -> &str {
    s.split(|c: char| c.is_whitespace()).next().unwrap_or("")
}

/// Register an AG background task announced in a tool's output, when it is not
/// already tracked.
///
/// Returns the registered record, or `None` when the output does not announce
/// a task or the process is already present.
pub fn register_from_tool_output(
    host: &dyn ProcessHost,
    session_id: SessionId,
    call_id: Option<&str>,
    args: &serde_json::Value,
    output: &str,
) -> Option<BackgroundProcess> {
    let notice = parse_task_notice(output)?;
    let id = process_id_for(&notice.full_task_id);
    if host.get(&id).is_some() {
        return None;
    }
    let mut process = BackgroundProcess::new(
        id,
        session_id,
        ProcessEngine::Antigravity,
        notice.description,
    );
    process.log_path = notice.log_path;
    if let Some(call_id) = call_id {
        process.tool_call_id = Some(call_id.to_string());
    }
    process.cwd = args
        .get("Cwd")
        .or_else(|| args.get("cwd"))
        .and_then(|value| value.as_str())
        .map(|s| s.to_string());
    let registered = host.register(process).ok()?;
    host.watch_log(&registered.id);
    Some(registered)
}

/// Apply every AG task signal found in `text` to the registry:
///
/// - each completion finishes its process as `Exited`;
/// - a restart notice finishes every running AG process of `session_id` as
///   `Lost`.
pub fn apply_task_messages(host: &dyn ProcessHost, session_id: SessionId, text: &str) {
    for completion in parse_task_completions(text) {
        let id = process_id_for(&completion.full_task_id);
        let _ = host.finish(&id, ProcessStatus::Exited, completion.exit_code);
    }
    if is_restart_notice(text) {
        for process in host.list(session_id) {
            if process.engine == ProcessEngine::Antigravity && process.is_running() {
                let _ = host.finish(&process.id, ProcessStatus::Lost, None);
            }
        }
    }
}

#[cfg(test)]
#[path = "antigravity_tasks_tests.rs"]
mod antigravity_tasks_tests;
