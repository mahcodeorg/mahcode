//! `process_list`, `process_output` and `process_kill`: follow-up tools for
//! background processes started by `shell` (promoted, `background: true` or
//! leftover). They talk to the daemon through
//! [`ToolContext::process_host`] and only ever expose processes owned by the
//! calling session.

use std::sync::Arc;

use chrono::Utc;
use serde::Deserialize;
use serde_json::json;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{BackgroundProcess, ProcessHost, ToolResult};

/// Default `tail_bytes` for `process_output`.
pub const DEFAULT_TAIL_BYTES: usize = 16_384;
/// Largest accepted `tail_bytes` for `process_output`.
pub const MAX_TAIL_BYTES: usize = 262_144;

/// Names of the background-process tools, in registration order.
pub const PROCESS_TOOL_NAMES: [&str; 3] = ["process_list", "process_output", "process_kill"];

/// All three process tools, ready to register.
pub fn process_tools() -> Vec<Arc<dyn AsyncTool>> {
    vec![
        Arc::new(ProcessListTool),
        Arc::new(ProcessOutputTool),
        Arc::new(ProcessKillTool),
    ]
}

fn host(ctx: &ToolContext) -> Result<&Arc<dyn ProcessHost>, ToolError> {
    ctx.process_host.as_ref().ok_or_else(|| {
        ToolError::ExecutionFailed(
            "background processes are unavailable: this session is not hosted by the mahcode daemon"
                .to_string(),
        )
    })
}

/// Look up `id`, hiding processes of other sessions behind "unknown".
fn owned(
    ctx: &ToolContext,
    host: &dyn ProcessHost,
    id: &str,
) -> Result<BackgroundProcess, ToolError> {
    host.get(id)
        .filter(|process| process.session_id == ctx.session_id)
        .ok_or_else(|| {
            ToolError::InvalidArguments(format!(
                "unknown background process '{id}' in this session; call process_list to see valid ids"
            ))
        })
}

#[derive(Deserialize)]
struct IdArgs {
    id: String,
    #[serde(default)]
    tail_bytes: Option<usize>,
}

fn parse_id(tool: &str, params: serde_json::Value) -> Result<IdArgs, ToolError> {
    serde_json::from_value(params)
        .map_err(|e| ToolError::InvalidArguments(format!("failed to parse {tool} arguments: {e}")))
}

/// One-line status such as `running for 12s` or `exited with code 1 after 3s`.
pub fn describe_status(process: &BackgroundProcess) -> String {
    let end = process.ended_at.unwrap_or_else(Utc::now);
    let secs = (end - process.started_at).num_seconds().max(0);
    let state = process.status.as_str();
    match (process.is_running(), process.exit_code) {
        (true, _) => format!("running for {secs}s"),
        (false, Some(code)) => format!("{state} with code {code} after {secs}s"),
        (false, None) => format!("{state} after {secs}s"),
    }
}

fn ok(call_id: &str, output: String) -> ToolResult {
    ToolResult {
        call_id: call_id.to_string(),
        output,
        is_error: false,
        images: Vec::new(),
    }
}

/// `process_list {}` — background processes of the calling session.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessListTool;

impl AsyncTool for ProcessListTool {
    fn name(&self) -> &str {
        "process_list"
    }

    fn description(&self) -> &str {
        "Lists the background processes of this session (commands started with shell background: true, foreground commands moved to the background after their timeout, and leftover processes), newest first, with id, status and command."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object", "properties": {} })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let processes = host(ctx)?.list(ctx.session_id);
            if processes.is_empty() {
                return Ok(ok(
                    call_id,
                    "No background processes in this session.".into(),
                ));
            }
            let lines: Vec<String> = processes
                .iter()
                .map(|p| format!("{}  [{}]  {}", p.id, describe_status(p), p.command))
                .collect();
            Ok(ok(call_id, lines.join("\n")))
        })
    }
}

/// `process_output { id, tail_bytes? }` — the end of a process log.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessOutputTool;

impl AsyncTool for ProcessOutputTool {
    fn name(&self) -> &str {
        "process_output"
    }

    fn description(&self) -> &str {
        "Shows the status and the last output (combined stdout/stderr log) of one background process of this session."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "Background process id (e.g. bp_…), from shell or process_list." },
                "tail_bytes": { "type": "integer", "description": "How many bytes from the end of the log to return. Defaults to 16384; maximum 262144." }
            },
            "required": ["id"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let host = host(ctx)?;
            let args = parse_id("process_output", params)?;
            let process = owned(ctx, host.as_ref(), &args.id)?;
            let max = args
                .tail_bytes
                .unwrap_or(DEFAULT_TAIL_BYTES)
                .clamp(1, MAX_TAIL_BYTES);
            let tail = host.tail(&process.id, max).unwrap_or_default();
            let body = if tail.is_empty() {
                "(no output)".to_string()
            } else {
                tail
            };
            Ok(ok(
                call_id,
                format!(
                    "Process {} [{}]: {}\n--- output (last {max} bytes at most) ---\n{body}",
                    process.id,
                    describe_status(&process),
                    process.command
                ),
            ))
        })
    }
}

/// `process_kill { id }` — terminate a running background process.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessKillTool;

impl AsyncTool for ProcessKillTool {
    fn name(&self) -> &str {
        "process_kill"
    }

    fn description(&self) -> &str {
        "Stops a running background process of this session: SIGTERM to its whole process group, then SIGKILL after a short grace period."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "Background process id (e.g. bp_…), from shell or process_list." }
            },
            "required": ["id"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let host = host(ctx)?;
            let args = parse_id("process_kill", params)?;
            let process = owned(ctx, host.as_ref(), &args.id)?;
            if !process.is_running() {
                return Err(ToolError::ExecutionFailed(format!(
                    "background process {} is not running ({})",
                    process.id,
                    describe_status(&process)
                )));
            }
            let killed = host.kill(&process.id).map_err(ToolError::ExecutionFailed)?;
            Ok(ok(
                call_id,
                format!(
                    "Killed background process {} ({}).",
                    killed.id, killed.command
                ),
            ))
        })
    }
}

#[cfg(all(test, unix))]
#[path = "process_tools_tests.rs"]
mod process_tools_tests;
