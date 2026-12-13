//! Recognize Claude Code tool calls that only wait for other work.
//!
//! A person's message normally reaches Claude Code at the next tool boundary,
//! so real work (`cargo test`, a build, an edit) finishes first. A call that
//! merely waits for background work — a polling loop on a log file, `sleep N;
//! tail …`, `tail -f`, a blocking task-output read — can hold the message for
//! minutes or hours while doing nothing, so it is safe to interrupt.

use serde_json::Value;

/// `true` when a top-level Claude Code tool call only waits for other work.
pub fn is_wait_call(tool_name: &str, input: &Value) -> bool {
    match tool_name {
        // Blocking reads of a background task's output (`block` defaults on).
        "TaskOutput" | "AgentOutputTool" => input.get("block").and_then(Value::as_bool).unwrap_or(true),
        "Bash" => {
            !input.get("run_in_background").and_then(Value::as_bool).unwrap_or(false)
                && input.get("command").and_then(Value::as_str).is_some_and(is_wait_command)
        }
        _ => false,
    }
}

/// `true` when a shell command's foreground part is a wait: it starts with
/// `sleep`/`wait`, is an `until`/`while` polling loop that sleeps, follows a
/// file (`tail -f`), or watches a CI run. Leading `cd <dir> &&`, `timeout N`
/// and `bash -c '…'` wrappers are looked through.
pub fn is_wait_command(command: &str) -> bool {
    let mut rest = command.trim();
    while let Some(inner) = strip_cd(rest).or_else(|| strip_timeout(rest)).or_else(|| strip_shell_c(rest)) {
        rest = inner;
    }
    let (first, tail) = split_word(rest);
    match first {
        "sleep" | "wait" => true,
        "until" | "while" => tail.contains("sleep"),
        "tail" => tail.split_whitespace().take_while(|w| w.starts_with('-')).any(|w| {
            w == "--follow" || w.starts_with("--follow=") || (!w.starts_with("--") && (w.contains('f') || w.contains('F')))
        }),
        "gh" => tail.starts_with("run watch") || (tail.starts_with("pr checks") && tail.contains("--watch")),
        _ => false,
    }
}

/// First whitespace-separated word and the trimmed remainder.
fn split_word(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    match s.find(char::is_whitespace) {
        Some(end) => (&s[..end], s[end..].trim_start()),
        None => (s, ""),
    }
}

/// `cd <dir> && rest` / `cd <dir>; rest` → `rest`.
fn strip_cd(s: &str) -> Option<&str> {
    let (first, _) = split_word(s);
    if first != "cd" {
        return None;
    }
    let end = [s.find("&&").map(|i| i + 2), s.find(';').map(|i| i + 1)].into_iter().flatten().min()?;
    Some(s[end..].trim_start())
}

/// `timeout [-s SIG] [-k D] [--opt] DURATION rest` → `rest`.
fn strip_timeout(s: &str) -> Option<&str> {
    let (first, mut rest) = split_word(s);
    if first != "timeout" {
        return None;
    }
    loop {
        let (word, after) = split_word(rest);
        if word.is_empty() {
            return None;
        }
        rest = after;
        match word {
            "-s" | "-k" | "--signal" | "--kill-after" => rest = split_word(rest).1,
            w if w.starts_with('-') => {}
            _ => return Some(rest),
        }
    }
}

/// `bash -c '…'` / `sh -lc "…"` → the quoted script (quotes left in place
/// at the end do not matter to the classifier).
fn strip_shell_c(s: &str) -> Option<&str> {
    let (first, rest) = split_word(s);
    if !matches!(first, "bash" | "sh" | "zsh") {
        return None;
    }
    let (flag, script) = split_word(rest);
    (flag.starts_with('-') && !flag.starts_with("--") && flag.contains('c'))
        .then(|| script.trim_start_matches(['\'', '"']))
}

#[cfg(test)]
#[path = "claude_wait_tests.rs"]
mod claude_wait_tests;
