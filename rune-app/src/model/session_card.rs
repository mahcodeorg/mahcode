//! What a session's overview card counts in its transcript: the edits per file and the subagents
//! it spawned (`session/overviewModel.ts`).

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::diff::{FileDiffModel, tool_diff_for};
use super::tool_label::is_subagent_tool_name;
use super::types::{Message, ToolCall};

/// One file's lines added and removed over every edit of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    pub edits: usize,
    /// The latest call that touched it: where "Jump to latest in chat" goes.
    pub last_call: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildState {
    Running,
    Completed,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subagent {
    pub call_id: String,
    pub agent: String,
    pub task: String,
    pub state: ChildState,
    /// The child session, once the daemon has named it.
    pub session: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// In the order each file was first edited.
    pub files: Vec<FileChange>,
    pub added: usize,
    pub removed: usize,
    pub edits: usize,
    pub last_call: Option<String>,
    /// In transcript order.
    pub subagents: Vec<Subagent>,
}

/// Lines per file of one finished call.
type Stats = Vec<(String, usize, usize)>;

/// Parsed edits by call id: a finished call never changes, so it is parsed once.
#[derive(Default)]
pub struct Memo(HashMap<String, Option<Stats>>);

fn counted(call: &ToolCall) -> bool {
    call.result.is_some() && !call.is_error
}

/// The diffs of one call, for the dialog of a file.
pub fn file_diffs(messages: &[Message], path: &str) -> Vec<FileDiffModel> {
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for call in messages.iter().flat_map(|m| &m.tool_calls) {
        if !seen.insert(call.id.as_str()) || !counted(call) {
            continue;
        }
        let Some(diff) = diff_of(call) else {
            continue;
        };
        out.extend(diff.into_iter().filter(|f| display_path(&f.path) == path));
    }
    out
}

fn diff_of(call: &ToolCall) -> Option<Vec<FileDiffModel>> {
    // Engines name their edit tools differently; the transcript maps them the same way.
    let canon = crate::ui::transcript::diff::canonical::canonical_diff_tool(
        &call.tool_name,
        &call.arguments,
    );
    let (name, args) = match &canon {
        Some((name, args)) => (*name, args),
        None => (call.tool_name.as_str(), &call.arguments),
    };
    tool_diff_for(name, args).map(|d| d.files)
}

fn display_path(path: &str) -> &str {
    if path.is_empty() {
        "(unknown file)"
    } else {
        path
    }
}

fn record(args: &Value) -> Option<serde_json::Map<String, Value>> {
    match args {
        Value::Object(map) => Some(map.clone()),
        Value::String(raw) => serde_json::from_str(raw).ok(),
        _ => None,
    }
}

fn first(record: Option<&serde_json::Map<String, Value>>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        let text = record?.get(*key)?.as_str()?;
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!line.is_empty()).then_some(line)
    })
}

/// The child a background spawn answered with.
fn background_child(result: Option<&str>) -> Option<String> {
    let parsed: Value = serde_json::from_str(result?).ok()?;
    if parsed.get("status")?.as_str()? != "spawned" || parsed.get("mode")?.as_str()? != "background"
    {
        return None;
    }
    ["child_session_id", "conversationId"]
        .iter()
        .find_map(|k| parsed.get(*k)?.as_str().map(str::to_owned))
}

fn subagent(call: &ToolCall) -> Subagent {
    let args = record(&call.arguments);
    let background = background_child(call.result.as_deref());
    let state = if call.is_error {
        ChildState::Failed
    } else if call.result.is_none() {
        ChildState::Running
    } else {
        ChildState::Completed
    };
    Subagent {
        call_id: call.id.clone(),
        agent: first(
            args.as_ref(),
            &[
                "Role",
                "role",
                "display_name",
                "name",
                "agent",
                "subagent_type",
                "TypeName",
                "type_name",
            ],
        )
        .unwrap_or_else(|| "agent".to_owned()),
        task: first(args.as_ref(), &["description", "prompt", "task", "Prompt"])
            .unwrap_or_default(),
        state,
        session: background.or_else(|| call.child_session_id.clone()),
    }
}

/// `files` is off while no card is on screen: a phone's bar asks only about subagents, and parsing
/// every edit for that would slow the chat down.
pub fn summary(messages: &[Message], memo: &mut Memo, files: bool) -> Summary {
    let mut out = Summary::default();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for call in messages.iter().flat_map(|m| &m.tool_calls) {
        if !seen.insert(call.id.as_str()) {
            continue;
        }
        if is_subagent_tool_name(&call.tool_name) {
            out.subagents.push(subagent(call));
            continue;
        }
        if !files || !counted(call) {
            continue;
        }
        if !memo.0.contains_key(&call.id) {
            let stats = diff_of(call).map(|files| {
                files
                    .iter()
                    .map(|f| {
                        (
                            display_path(&f.path).to_owned(),
                            f.stats.added,
                            f.stats.removed,
                        )
                    })
                    .collect()
            });
            memo.0.insert(call.id.clone(), stats);
        }
        let Some(Some(stats)) = memo.0.get(&call.id) else {
            continue;
        };
        out.edits += 1;
        out.last_call = Some(call.id.clone());
        for (path, added, removed) in stats {
            out.added += added;
            out.removed += removed;
            let i = *at.entry(path.clone()).or_insert_with(|| {
                out.files.push(FileChange {
                    path: path.clone(),
                    added: 0,
                    removed: 0,
                    edits: 0,
                    last_call: String::new(),
                });
                out.files.len() - 1
            });
            let file = &mut out.files[i];
            file.added += added;
            file.removed += removed;
            file.edits += 1;
            file.last_call = call.id.clone();
        }
    }
    out
}
