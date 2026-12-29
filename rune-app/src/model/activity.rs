//! Live activity line state machine (`frontend/src/session/activity.ts`).
//!
//! Pure functions: `next_phase` advances the current stream phase from live events, and
//! `derive_activity` resolves one quiet status line at the end of a running transcript.

use serde_json::Value;

use super::wire::Event;

/// No event for this long (and nothing long-running in flight) reads as "quiet".
pub const QUIET_AFTER_MS: i64 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Approval,
    Question,
    Compacting,
    Retry,
    Tool,
    Subagent,
    Preparing,
    Thinking,
    Writing,
    Quiet,
    Working,
    Background,
}

impl ActivityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityKind::Approval => "approval",
            ActivityKind::Question => "question",
            ActivityKind::Compacting => "compacting",
            ActivityKind::Retry => "retry",
            ActivityKind::Tool => "tool",
            ActivityKind::Subagent => "subagent",
            ActivityKind::Preparing => "preparing",
            ActivityKind::Thinking => "thinking",
            ActivityKind::Writing => "writing",
            ActivityKind::Quiet => "quiet",
            ActivityKind::Working => "working",
            ActivityKind::Background => "background",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamPhase {
    Thinking {
        since_ms: i64,
    },
    Writing {
        since_ms: i64,
    },
    Preparing {
        since_ms: i64,
        call_id: String,
        tool: String,
    },
    Compacting {
        since_ms: i64,
    },
    Model {
        since_ms: i64,
    },
}

impl StreamPhase {
    pub fn since_ms(&self) -> i64 {
        match self {
            StreamPhase::Thinking { since_ms }
            | StreamPhase::Writing { since_ms }
            | StreamPhase::Preparing { since_ms, .. }
            | StreamPhase::Compacting { since_ms }
            | StreamPhase::Model { since_ms } => *since_ms,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningTool {
    pub call_id: String,
    pub name: String,
    pub args: Value,
    pub started_at_ms: Option<i64>,
    pub is_subagent: bool,
    pub subagent_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityRetry<'a> {
    pub attempt: u32,
    pub max_retries: u32,
    pub retry_in_seconds: u64,
    pub error: &'a str,
    pub at_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct ActivitySource<'a> {
    pub running: bool,
    pub summarizing: bool,
    pub compacting: bool,
    pub compacting_since_ms: Option<i64>,
    pub phase: Option<&'a StreamPhase>,
    pub last_event_at_ms: Option<i64>,
    pub turn_started_at_ms: Option<i64>,
    pub permission_tool: Option<&'a str>,
    pub question: bool,
    pub retry: Option<ActivityRetry<'a>>,
    pub running_tools: &'a [RunningTool],
    pub streaming_thinking_len: usize,
    pub streaming_content_len: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub kind: ActivityKind,
    pub label: String,
    pub detail: Option<String>,
    pub since_ms: Option<i64>,
    pub tokens: Option<u64>,
}

/// Phase after `event`; `None` once the turn is no longer running.
pub fn next_phase(
    phase: Option<StreamPhase>,
    event: &Event,
    running: bool,
    now_ms: i64,
) -> Option<StreamPhase> {
    if !running {
        return None;
    }
    match event {
        Event::ThinkingDelta { .. } => match phase {
            Some(StreamPhase::Thinking { .. }) => phase,
            _ => Some(StreamPhase::Thinking { since_ms: now_ms }),
        },
        Event::TokenDelta { delta, .. } => {
            if delta.is_empty() {
                return phase;
            }
            match phase {
                Some(StreamPhase::Writing { .. }) => phase,
                _ => Some(StreamPhase::Writing { since_ms: now_ms }),
            }
        }
        Event::ToolStarted { .. } => None,
        Event::CompactionStarted { .. } => Some(StreamPhase::Compacting { since_ms: now_ms }),
        Event::ToolCompleted { .. }
        | Event::CompactionCompleted { .. }
        | Event::TurnCompleted { .. } => Some(StreamPhase::Model { since_ms: now_ms }),
        Event::SessionStatusChanged { .. } => {
            phase.or(Some(StreamPhase::Model { since_ms: now_ms }))
        }
        _ => phase,
    }
}

pub fn is_command_tool(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "shell" | "bash" | "exec_command" | "shell_command" | "local_shell" | "execute_command"
    )
}

pub fn display_name(name: &str) -> String {
    if is_command_tool(name) {
        return "command".to_owned();
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "tool".to_owned(),
    }
}

pub fn command_of(tool: &RunningTool) -> Option<String> {
    if !is_command_tool(&tool.name) {
        return None;
    }
    let obj = tool.args.as_object()?;
    let cmd = obj
        .get("command")
        .or_else(|| obj.get("cmd"))
        .and_then(|v| v.as_str())?
        .trim();
    if cmd.is_empty() {
        None
    } else {
        Some(cmd.to_owned())
    }
}

fn tool_subject(tool: &RunningTool) -> String {
    if let Some(cmd) = command_of(tool) {
        return cmd.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    if let Some(obj) = tool.args.as_object() {
        for key in ["file_path", "path", "pattern", "query", "url"] {
            if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
                let s = v.trim();
                if !s.is_empty() {
                    return s.to_owned();
                }
            }
        }
    }
    String::new()
}

fn retry_reason(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if lower.contains("rate limit")
        || lower.contains("rate_limit")
        || lower.contains("429")
        || lower.contains("too many requests")
    {
        "rate limit"
    } else if lower.contains("overload") || lower.contains("529") || lower.contains("capacity") {
        "overloaded"
    } else if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("no event for")
    {
        "timeout"
    } else {
        "provider error"
    }
}

fn streamed_tokens(len: usize) -> Option<u64> {
    (len >= 400).then_some(((len as f64) / 4.0).round() as u64)
}

fn tool_activity(tools: &[RunningTool]) -> Option<Activity> {
    if tools.is_empty() {
        return None;
    }
    let since_ms = tools.iter().filter_map(|t| t.started_at_ms).min();
    let subagents: Vec<_> = tools.iter().filter(|t| t.is_subagent).collect();
    if subagents.len() == tools.len() {
        let label = if subagents.len() == 1 {
            match subagents[0].subagent_name.as_deref() {
                Some(n) if !n.trim().is_empty() => format!("Waiting for subagent {}", n.trim()),
                _ => "Waiting for subagent".to_owned(),
            }
        } else {
            format!("Waiting for {} subagents", subagents.len())
        };
        return Some(Activity {
            kind: ActivityKind::Subagent,
            label,
            detail: None,
            since_ms,
            tokens: None,
        });
    }
    if tools.len() == 1 {
        let t = &tools[0];
        let detail = tool_subject(t);
        return Some(Activity {
            kind: ActivityKind::Tool,
            label: format!("Running {}", display_name(&t.name)),
            detail: (!detail.is_empty()).then_some(detail),
            since_ms,
            tokens: None,
        });
    }
    let mut names: Vec<String> = Vec::new();
    for t in tools {
        let n = display_name(&t.name);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    if names.len() == 1 && names[0] == "command" {
        return Some(Activity {
            kind: ActivityKind::Tool,
            label: format!("Running {} commands", tools.len()),
            detail: None,
            since_ms,
            tokens: None,
        });
    }
    Some(Activity {
        kind: ActivityKind::Tool,
        label: format!("Running {} tools", tools.len()),
        detail: Some(names.join(", ")),
        since_ms,
        tokens: None,
    })
}

/// Resolves the single status line at the end of a running transcript.
/// Priority matches `frontend/src/session/activity.ts` exactly:
/// approval, question, compacting, retry, tool/subagent, preparing, thinking/writing, quiet, working.
pub fn derive_activity(source: &ActivitySource<'_>, now_ms: i64) -> Option<Activity> {
    if source.summarizing || !source.running {
        return None;
    }
    let last_at = source.last_event_at_ms.or(source.turn_started_at_ms);

    if let Some(tool) = source.permission_tool {
        let detail = if is_command_tool(tool) {
            "Command".to_owned()
        } else {
            display_name(tool)
        };
        return Some(Activity {
            kind: ActivityKind::Approval,
            label: "Waiting for approval".to_owned(),
            detail: Some(detail),
            since_ms: None,
            tokens: None,
        });
    }
    if source.question {
        return Some(Activity {
            kind: ActivityKind::Question,
            label: "Waiting for your answer".to_owned(),
            detail: None,
            since_ms: None,
            tokens: None,
        });
    }
    if source.compacting || matches!(source.phase, Some(StreamPhase::Compacting { .. })) {
        let since_ms = source.compacting_since_ms.or(match source.phase {
            Some(StreamPhase::Compacting { since_ms }) => Some(*since_ms),
            _ => None,
        });
        return Some(Activity {
            kind: ActivityKind::Compacting,
            label: "Compacting context".to_owned(),
            detail: None,
            since_ms,
            tokens: None,
        });
    }
    if let Some(retry) = &source.retry {
        let elapsed_s = ((now_ms - retry.at_ms).max(0)) / 1000;
        let remaining = retry.retry_in_seconds.saturating_sub(elapsed_s as u64);
        let detail = if remaining > 0 {
            format!(
                "attempt {}/{} in {remaining}s",
                retry.attempt, retry.max_retries
            )
        } else {
            format!("attempt {}/{}", retry.attempt, retry.max_retries)
        };
        return Some(Activity {
            kind: ActivityKind::Retry,
            label: format!("Retrying ({})", retry_reason(retry.error)),
            detail: Some(detail),
            since_ms: None,
            tokens: None,
        });
    }

    if let Some(tool) = tool_activity(source.running_tools) {
        return Some(tool);
    }
    if let Some(StreamPhase::Preparing { since_ms, tool, .. }) = source.phase {
        return Some(Activity {
            kind: ActivityKind::Preparing,
            label: format!("Preparing {}", display_name(tool)),
            detail: None,
            since_ms: Some(*since_ms),
            tokens: None,
        });
    }

    let quiet_for = last_at.map_or(0, |t| (now_ms - t).max(0));
    if quiet_for < QUIET_AFTER_MS {
        if let Some(StreamPhase::Thinking { since_ms }) = source.phase {
            return Some(Activity {
                kind: ActivityKind::Thinking,
                label: "Thinking".to_owned(),
                detail: None,
                since_ms: Some(*since_ms),
                tokens: streamed_tokens(source.streaming_thinking_len),
            });
        }
        if let Some(StreamPhase::Writing { since_ms }) = source.phase {
            return Some(Activity {
                kind: ActivityKind::Writing,
                label: "Writing response".to_owned(),
                detail: None,
                since_ms: Some(*since_ms),
                tokens: streamed_tokens(source.streaming_content_len),
            });
        }
    }
    if quiet_for >= QUIET_AFTER_MS {
        return Some(Activity {
            kind: ActivityKind::Quiet,
            label: "Working".to_owned(),
            detail: Some(format!("no output for {}s", quiet_for / 1000)),
            since_ms: None,
            tokens: None,
        });
    }
    Some(Activity {
        kind: ActivityKind::Working,
        label: "Working".to_owned(),
        detail: None,
        since_ms: source.phase.map(StreamPhase::since_ms).or(last_at),
        tokens: None,
    })
}
