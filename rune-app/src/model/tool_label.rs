//! Phase-aware verbs, concise targets, and icon keys for tool call lines.
//! Ports `frontend/src/components/session/tools/toolLineLabel.ts` and `canonical.ts`.

use serde_json::{Map, Value};

use super::activity_args::summarize_tool_args;
use super::diff::{arg_path, parse_args, short_path};
use super::types::ToolCall;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolPhase {
    Running,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolLineIcon {
    Read,
    Search,
    List,
    Shell,
    Edit,
    Web,
    Mcp,
    Subagent,
    Todo,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolLineLabel {
    pub verb: String,
    pub target: String,
    pub icon: ToolLineIcon,
    pub mono: bool,
}

type PhaseVerbs = (&'static str, &'static str, &'static str);

struct ToolSpec {
    verbs: PhaseVerbs,
    icon: ToolLineIcon,
    mono: bool,
}

fn tool_spec(name: &str) -> Option<ToolSpec> {
    let (verbs, icon, mono) = match name {
        "read" => (
            ("Reading", "Read", "Couldn't read"),
            ToolLineIcon::Read,
            true,
        ),
        "edit" | "multiedit" | "str_replace" | "replace" | "patch" | "apply_patch" => (
            ("Editing", "Edited", "Couldn't edit"),
            ToolLineIcon::Edit,
            true,
        ),
        "write" | "create" | "create_file" => (
            ("Writing", "Wrote", "Couldn't write"),
            ToolLineIcon::Edit,
            true,
        ),
        "shell" | "bash" => (
            ("Running", "Ran", "Couldn't run"),
            ToolLineIcon::Shell,
            true,
        ),
        "grep" | "glob" => (
            ("Searching", "Searched", "Couldn't search"),
            ToolLineIcon::Search,
            true,
        ),
        "ls" | "list" => (
            ("Listing", "Listed", "Couldn't list"),
            ToolLineIcon::List,
            true,
        ),
        "web_fetch" | "webfetch" | "web_crawl" | "web_screenshot" => (
            ("Fetching", "Fetched", "Couldn't fetch"),
            ToolLineIcon::Web,
            true,
        ),
        "web_search" | "websearch" => (
            ("Searching", "Searched", "Couldn't search"),
            ToolLineIcon::Search,
            false,
        ),
        "todo" | "todowrite" => (
            (
                "Updating the plan",
                "Updated the plan",
                "Couldn't update the plan",
            ),
            ToolLineIcon::Todo,
            false,
        ),
        "todoread" => (
            ("Reading", "Read", "Couldn't read"),
            ToolLineIcon::Todo,
            false,
        ),
        "question" => (
            ("Asking", "Asked", "Couldn't ask"),
            ToolLineIcon::Other,
            false,
        ),
        "skill" => (
            ("Loading skill", "Loaded skill", "Couldn't load skill"),
            ToolLineIcon::Other,
            false,
        ),
        "agents" => (
            ("Listing", "Listed", "Couldn't list"),
            ToolLineIcon::Subagent,
            false,
        ),
        "child_sessions" => (
            (
                "Checking subagents",
                "Checked subagents",
                "Couldn't check subagents",
            ),
            ToolLineIcon::Subagent,
            false,
        ),
        "session_migration" => (
            ("Switching", "Switched", "Couldn't switch"),
            ToolLineIcon::Other,
            false,
        ),
        _ => return None,
    };
    Some(ToolSpec { verbs, icon, mono })
}

/// Fast name-only check so ordinary tools (`read`, `shell`, `grep`, ...) never hash arguments
/// or touch the prepared-diff cache.
pub fn is_diff_tool_name(raw_name: &str) -> bool {
    let base = raw_name
        .rsplit_once("__")
        .map_or(raw_name, |(_, rest)| rest);
    matches!(
        base,
        "edit"
            | "str_replace"
            | "replace"
            | "multiedit"
            | "multi_edit"
            | "write"
            | "create"
            | "create_file"
            | "write_file"
            | "patch"
            | "apply_patch"
            | "Edit"
            | "MultiEdit"
            | "Write"
            | "NotebookEdit"
            | "edit_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "write_to_file"
    )
}

pub fn is_subagent_tool_name(name: &str) -> bool {
    matches!(
        name,
        "subagent" | "spawn_agent" | "invoke_subagent" | "Agent" | "Task"
    )
}

/// True for `create_session`, including MCP-prefixed forms (`mcp__<server>__create_session`,
/// `<server>/create_session`, `<server>.create_session`).
pub fn is_create_session_tool(name: &str) -> bool {
    let raw = name.trim();
    if raw == "create_session" {
        return true;
    }
    if raw.starts_with("mcp__")
        && raw.ends_with("__create_session")
        && raw.len() > "mcp__".len() + "create_session".len() + 2
    {
        return true;
    }
    if (raw.ends_with("/create_session") || raw.ends_with(".create_session"))
        && raw.len() > "create_session".len() + 1
    {
        return true;
    }
    false
}

/// Whether consecutive calls to this tool may be combined into a group card.
pub fn is_groupable_tool(name: &str) -> bool {
    !is_diff_tool_name(name) && !is_subagent_tool_name(name) && !is_create_session_tool(name)
}

pub fn tool_phase(completed: bool, is_error: bool) -> ToolPhase {
    if !completed {
        return ToolPhase::Running;
    }
    if is_error {
        ToolPhase::Failed
    } else {
        ToolPhase::Completed
    }
}

fn pick_verb(verbs: PhaseVerbs, phase: ToolPhase) -> &'static str {
    match phase {
        ToolPhase::Running => verbs.0,
        ToolPhase::Completed => verbs.1,
        ToolPhase::Failed => verbs.2,
    }
}

fn truncate_text(text: &str, max: usize) -> String {
    if text.chars().count() > max && max > 0 {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_owned()
    }
}

fn format_command_target(command: &str) -> String {
    let first_line = command.lines().next().unwrap_or("").trim();
    truncate_text(first_line, 80)
}

fn format_url_target(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((_, rest)) = trimmed.split_once("://") {
        let no_frag = rest.split('#').next().unwrap_or(rest);
        let no_query = no_frag.split('?').next().unwrap_or(no_frag);
        let (host, path) = match no_query.find('/') {
            Some(idx) => {
                let p = &no_query[idx..];
                (&no_query[..idx], if p == "/" { "" } else { p })
            }
            None => (no_query, ""),
        };
        if !host.is_empty() {
            return truncate_text(&format!("{host}{path}"), 80);
        }
    }
    truncate_text(trimmed, 80)
}

fn str_collapsed(record: Option<&Map<String, Value>>, keys: &[&str]) -> String {
    let Some(map) = record else {
        return String::new();
    };
    for key in keys {
        if let Some(Value::String(s)) = map.get(*key)
            && !s.trim().is_empty()
        {
            return s.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    String::new()
}

fn num_field(record: &Map<String, Value>, key: &str) -> Option<i64> {
    match record.get(key)? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn apply_line_range(record: &Map<String, Value>, out: &mut Map<String, Value>) {
    let start = num_field(record, "StartLine");
    let end = num_field(record, "EndLine");
    if let Some(s) = start {
        out.insert("offset".to_owned(), Value::from(s));
    }
    if let Some(e) = end {
        out.insert("limit".to_owned(), Value::from(e - start.unwrap_or(1) + 1));
    }
}

fn pick_field<'a>(record: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| record.get(*k))
}

fn edit_chunks(value: Option<&Value>) -> Option<Vec<Value>> {
    let owned;
    let list = match value? {
        Value::Array(arr) => arr,
        Value::String(s) => {
            owned = serde_json::from_str::<Value>(s).ok()?;
            owned.as_array()?
        }
        _ => return None,
    };
    let mut out = Vec::new();
    for chunk in list {
        if let Some(c) = parse_args(chunk) {
            let mut m = Map::new();
            let old = pick_field(&c, &["TargetContent", "Target"])
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            let new = pick_field(&c, &["ReplacementContent", "Replacement"])
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            m.insert("old_string".to_owned(), old);
            m.insert("new_string".to_owned(), new);
            out.push(Value::Object(m));
        }
    }
    Some(out)
}

/// Maps external-engine tool calls (Claude Code, Antigravity) onto mahcode's vocabulary.
pub fn canonical_tool(name: &str, args: &Value) -> (String, Value) {
    let map_with = |target: &str, f: fn(&Map<String, Value>) -> Map<String, Value>| {
        let next_args = parse_args(args).map(|r| Value::Object(f(&r)));
        (target.to_owned(), next_args.unwrap_or_else(|| args.clone()))
    };
    match name {
        // Claude Code
        "Edit" => ("edit".to_owned(), args.clone()),
        "MultiEdit" => ("multiedit".to_owned(), args.clone()),
        "Write" => ("write".to_owned(), args.clone()),
        "NotebookEdit" => map_with("edit", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("notebook_path") {
                m.insert("path".to_owned(), p.clone());
            }
            m.insert("old_string".to_owned(), Value::String(String::new()));
            m.insert(
                "new_string".to_owned(),
                r.get("new_source")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
            );
            m
        }),
        "Bash" => ("shell".to_owned(), args.clone()),
        "Read" => ("read".to_owned(), args.clone()),
        "Grep" => map_with("grep", |r| {
            let mut m = r.clone();
            if let Some(inc) = r.get("glob").or_else(|| r.get("type")) {
                m.insert("include".to_owned(), inc.clone());
            }
            m
        }),
        "Glob" => ("glob".to_owned(), args.clone()),
        "LS" => ("list".to_owned(), args.clone()),
        "WebFetch" => ("web_fetch".to_owned(), args.clone()),
        "WebSearch" => ("web_search".to_owned(), args.clone()),
        "TodoWrite" => ("todowrite".to_owned(), args.clone()),
        "Skill" => map_with("skill", |r| {
            let mut m = r.clone();
            if let Some(n) = r.get("skill").or_else(|| r.get("name")) {
                m.insert("name".to_owned(), n.clone());
            }
            m
        }),
        // Antigravity
        "edit_file" => {
            if let Some(r) = parse_args(args) {
                let path = r.get("Path").cloned().unwrap_or(Value::Null);
                if let Some(edits) = edit_chunks(r.get("Edits")) {
                    let mut m = Map::new();
                    m.insert("path".to_owned(), path);
                    m.insert("edits".to_owned(), Value::Array(edits));
                    return ("multiedit".to_owned(), Value::Object(m));
                }
                let mut m = Map::new();
                m.insert("path".to_owned(), path);
                m.insert(
                    "old_string".to_owned(),
                    r.get("Target")
                        .cloned()
                        .unwrap_or_else(|| Value::String(String::new())),
                );
                m.insert(
                    "new_string".to_owned(),
                    r.get("Replacement")
                        .cloned()
                        .unwrap_or_else(|| Value::String(String::new())),
                );
                ("edit".to_owned(), Value::Object(m))
            } else {
                ("edit".to_owned(), args.clone())
            }
        }
        "replace_file_content" => map_with("edit", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("TargetFile") {
                m.insert("path".to_owned(), p.clone());
            }
            m.insert(
                "old_string".to_owned(),
                r.get("TargetContent")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
            );
            m.insert(
                "new_string".to_owned(),
                r.get("ReplacementContent")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
            );
            m.insert(
                "replace_all".to_owned(),
                Value::Bool(r.get("AllowMultiple") == Some(&Value::Bool(true))),
            );
            m
        }),
        "multi_replace_file_content" => map_with("multiedit", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("TargetFile") {
                m.insert("path".to_owned(), p.clone());
            }
            m.insert(
                "edits".to_owned(),
                Value::Array(edit_chunks(r.get("ReplacementChunks")).unwrap_or_default()),
            );
            m
        }),
        "write_to_file" => map_with("write", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("TargetFile") {
                m.insert("path".to_owned(), p.clone());
            }
            m.insert(
                "content".to_owned(),
                r.get("CodeContent")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
            );
            m
        }),
        "write_file" => map_with("write", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("Path") {
                m.insert("path".to_owned(), p.clone());
            }
            m.insert(
                "content".to_owned(),
                r.get("Content")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
            );
            m
        }),
        "run_command" => map_with("shell", |r| {
            let mut m = Map::new();
            if let Some(c) = r.get("CommandLine") {
                m.insert("command".to_owned(), c.clone());
            }
            if let Some(cwd) = r.get("Cwd") {
                m.insert("cwd".to_owned(), cwd.clone());
            }
            m
        }),
        "view_file" => map_with("read", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("AbsolutePath") {
                m.insert("path".to_owned(), p.clone());
            }
            apply_line_range(r, &mut m);
            m
        }),
        "read_file" => map_with("read", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("Path") {
                m.insert("path".to_owned(), p.clone());
            }
            apply_line_range(r, &mut m);
            m
        }),
        "grep_search" => map_with("grep", |r| {
            let mut m = Map::new();
            if let Some(q) = r.get("Query") {
                m.insert("pattern".to_owned(), q.clone());
            }
            if let Some(p) = r.get("SearchPath") {
                m.insert("path".to_owned(), p.clone());
            }
            if let Some(inc) = r.get("Includes") {
                m.insert("include".to_owned(), inc.clone());
            }
            m
        }),
        "find_by_name" => map_with("glob", |r| {
            let mut m = Map::new();
            if let Some(p) = r.get("Pattern") {
                m.insert("pattern".to_owned(), p.clone());
            }
            if let Some(d) = r.get("SearchDirectory") {
                m.insert("path".to_owned(), d.clone());
            }
            m
        }),
        "list_dir" => map_with("list", |r| {
            let mut m = Map::new();
            if let Some(d) = r.get("DirectoryPath") {
                m.insert("path".to_owned(), d.clone());
            }
            m
        }),
        "search_web" => map_with("web_search", |r| {
            let mut m = Map::new();
            if let Some(q) = r.get("query").or_else(|| r.get("Query")) {
                m.insert("query".to_owned(), q.clone());
            }
            m
        }),
        "read_url_content" => map_with("web_fetch", |r| {
            let mut m = Map::new();
            if let Some(u) = r.get("Url").or_else(|| r.get("url")) {
                m.insert("url".to_owned(), u.clone());
            }
            m
        }),
        _ => (name.to_owned(), args.clone()),
    }
}

fn mcp_parts(raw_name: &str, record: Option<&Map<String, Value>>) -> (String, String) {
    if let Some(rest) = raw_name.strip_prefix("mcp__") {
        if let Some((server, tool)) = rest.split_once("__") {
            return (server.to_owned(), tool.to_owned());
        }
        return ("mcp".to_owned(), rest.to_owned());
    }
    let server = str_collapsed(record, &["ServerName", "server"]);
    let tool = str_collapsed(record, &["ToolName", "tool"]);
    (server, tool)
}

fn patch_target(record: Option<&Map<String, Value>>) -> String {
    let Some(map) = record else {
        return String::new();
    };
    let direct = arg_path(map);
    if !direct.is_empty() {
        return short_path(direct);
    }
    if let Some(Value::Array(changes)) = map.get("changes")
        && !changes.is_empty()
    {
        if changes.len() == 1 {
            let p = parse_args(&changes[0])
                .map(|m| arg_path(&m).to_owned())
                .unwrap_or_default();
            return if p.is_empty() {
                "1 file".to_owned()
            } else {
                short_path(&p)
            };
        }
        return format!("{} files", changes.len());
    }
    String::new()
}

fn extract_target(name: &str, args: &Value) -> String {
    let record = parse_args(args);
    let rec = record.as_ref();
    match name {
        "read" | "edit" | "multiedit" | "str_replace" | "replace" | "write" | "create"
        | "create_file" | "ls" | "list" => {
            let path = rec.map(arg_path).unwrap_or("");
            if path.is_empty() {
                String::new()
            } else {
                short_path(path)
            }
        }
        "patch" | "apply_patch" => patch_target(rec),
        "shell" | "bash" => rec
            .and_then(|m| m.get("command"))
            .and_then(Value::as_str)
            .map(format_command_target)
            .unwrap_or_default(),
        "grep" | "glob" => {
            let pattern = str_collapsed(rec, &["pattern"]);
            let where_dir = str_collapsed(rec, &["path"]);
            if pattern.is_empty() {
                if where_dir.is_empty() {
                    String::new()
                } else {
                    short_path(&where_dir)
                }
            } else if !where_dir.is_empty() {
                format!(
                    "{} in {}",
                    truncate_text(&pattern, 48),
                    short_path(&where_dir)
                )
            } else {
                truncate_text(&pattern, 64)
            }
        }
        "web_search" | "websearch" => truncate_text(&str_collapsed(rec, &["query", "q"]), 80),
        "web_fetch" | "webfetch" | "web_crawl" | "web_screenshot" => {
            format_url_target(&str_collapsed(rec, &["url", "Url"]))
        }
        "todo" | "todowrite" => match rec.and_then(|m| m.get("todos")) {
            Some(Value::Array(todos)) => {
                let n = todos.len();
                format!("{n} item{}", if n == 1 { "" } else { "s" })
            }
            _ => String::new(),
        },
        "todoread" => "plan".to_owned(),
        "skill" => str_collapsed(rec, &["name", "skill"]),
        "agents" => str_collapsed(rec, &["pattern", "query", "name"]),
        "child_sessions" => str_collapsed(rec, &["action", "child_session_id"]),
        "session_migration" => {
            let from = str_collapsed(rec, &["from"]);
            let to = str_collapsed(rec, &["to"]);
            let move_part = if !from.is_empty() && !to.is_empty() {
                format!("{from} → {to}")
            } else if !from.is_empty() {
                from
            } else {
                to
            };
            let note = str_collapsed(rec, &["note"]);
            [move_part, note]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        }
        _ => summarize_tool_args(args, 80),
    }
}

/// Builds the verb, target, icon key, and monospace flag for a tool call line.
pub fn tool_line_label(call: &ToolCall, running: bool) -> ToolLineLabel {
    let completed = !running || call.result.is_some() || call.is_error;
    let phase = tool_phase(completed, call.is_error);

    if is_subagent_tool_name(&call.tool_name) {
        let record = parse_args(&call.arguments);
        let target = str_collapsed(
            record.as_ref(),
            &[
                "Role",
                "role",
                "name",
                "agent",
                "description",
                "prompt",
                "Prompt",
            ],
        );
        return ToolLineLabel {
            verb: pick_verb(("Running agent", "Ran agent", "Agent failed"), phase).to_owned(),
            target: truncate_text(&target, 64),
            icon: ToolLineIcon::Subagent,
            mono: false,
        };
    }

    let (name, args) = canonical_tool(&call.tool_name, &call.arguments);

    if name == "call_mcp_tool" || name.starts_with("mcp__") {
        let record = parse_args(&args);
        let (server, tool) = mcp_parts(&name, record.as_ref());
        let target = [server, tool]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        return ToolLineLabel {
            verb: pick_verb(("Running", "Ran", "Couldn't run"), phase).to_owned(),
            target: if target.is_empty() {
                call.tool_name.clone()
            } else {
                target
            },
            icon: ToolLineIcon::Mcp,
            mono: true,
        };
    }

    let Some(spec) = tool_spec(&name) else {
        return ToolLineLabel {
            verb: call.tool_name.clone(),
            target: summarize_tool_args(&args, 80),
            icon: ToolLineIcon::Other,
            mono: false,
        };
    };

    ToolLineLabel {
        verb: pick_verb(spec.verbs, phase).to_owned(),
        target: extract_target(&name, &args),
        icon: spec.icon,
        mono: spec.mono,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunCategory {
    Read,
    Edit,
    Write,
    Shell,
    Search,
    List,
    Fetch,
    Todo,
    Mcp,
    Other,
}

fn classify_for_run(raw_name: &str, raw_args: &Value) -> RunCategory {
    if raw_name == "call_mcp_tool" || raw_name.starts_with("mcp__") {
        return RunCategory::Mcp;
    }
    let (name, _) = canonical_tool(raw_name, raw_args);
    match name.as_str() {
        "read" => RunCategory::Read,
        "edit" | "multiedit" | "str_replace" | "replace" | "patch" | "apply_patch" => {
            RunCategory::Edit
        }
        "write" | "create" | "create_file" => RunCategory::Write,
        "shell" | "bash" => RunCategory::Shell,
        "grep" | "glob" | "web_search" | "websearch" => RunCategory::Search,
        "ls" | "list" => RunCategory::List,
        "web_fetch" | "webfetch" | "web_crawl" | "web_screenshot" => RunCategory::Fetch,
        "todo" | "todowrite" | "todoread" => RunCategory::Todo,
        _ => RunCategory::Other,
    }
}

fn plural(n: usize, singular: &str, plural_word: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural_word })
}

fn format_run_part(cat: RunCategory, count: usize, live: bool) -> String {
    match cat {
        RunCategory::Read => format!(
            "{} {}",
            if live { "reading" } else { "read" },
            plural(count, "file", "files")
        ),
        RunCategory::Edit => format!(
            "{} {}",
            if live { "editing" } else { "edited" },
            plural(count, "file", "files")
        ),
        RunCategory::Write => format!(
            "{} {}",
            if live { "writing" } else { "wrote" },
            plural(count, "file", "files")
        ),
        RunCategory::Shell => format!(
            "{} {}",
            if live { "running" } else { "ran" },
            plural(count, "command", "commands")
        ),
        RunCategory::Search => format!(
            "{} {}",
            if live { "searching" } else { "searched" },
            plural(count, "time", "times")
        ),
        RunCategory::List => format!(
            "{} {}",
            if live { "listing" } else { "listed" },
            plural(count, "dir", "dirs")
        ),
        RunCategory::Fetch => format!(
            "{} {}",
            if live { "fetching" } else { "fetched" },
            plural(count, "page", "pages")
        ),
        RunCategory::Todo => {
            if live {
                "updating the plan".to_owned()
            } else {
                "updated the plan".to_owned()
            }
        }
        RunCategory::Mcp => format!(
            "{} {}",
            if live { "running" } else { "ran" },
            plural(count, "MCP call", "MCP calls")
        ),
        RunCategory::Other => format!(
            "{} {}",
            if live { "running" } else { "ran" },
            plural(count, "step", "steps")
        ),
    }
}

/// Summarizes a sequence of `(call, running)` pairs as a run sentence without cloning calls.
pub fn run_sentence_refs<'a>(calls: impl IntoIterator<Item = (&'a ToolCall, bool)>) -> String {
    let items: Vec<(&'a ToolCall, bool)> = calls.into_iter().collect();
    if items.is_empty() {
        return String::new();
    }
    let live = items
        .iter()
        .any(|(c, running)| *running && c.result.is_none() && !c.is_error);
    let mut counts: Vec<(RunCategory, usize)> = Vec::new();
    for (call, running) in items {
        let completed = !running || call.result.is_some() || call.is_error;
        if live && completed {
            continue;
        }
        let cat = classify_for_run(&call.tool_name, &call.arguments);
        if let Some((_, n)) = counts.iter_mut().find(|(k, _)| *k == cat) {
            *n += 1;
        } else {
            counts.push((cat, 1));
        }
    }
    if counts.is_empty() {
        return String::new();
    }
    let joined = counts
        .into_iter()
        .map(|(cat, n)| format_run_part(cat, n, live))
        .collect::<Vec<_>>()
        .join(", ");
    let mut chars = joined.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = first.to_uppercase().collect::<String>() + chars.as_str();
    if live {
        out.push('…');
    }
    out
}

/// Summarizes a sequence of tool calls as a run sentence (e.g. `"Ran 7 commands"`,
/// `"Read 2 files, ran 1 command"`, `"Running 1 command…"`).
pub fn run_sentence(calls: &[(ToolCall, bool)]) -> String {
    run_sentence_refs(calls.iter().map(|(c, r)| (c, *r)))
}
