//! A chat's loaded messages, how pages merge into them, and the one line a tool call gets.

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::Value;

use super::types::{Message, Page, ToolCall};

/// The loaded part of one chat, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    pub messages: Vec<Message>,
    /// Older messages exist on the daemon.
    pub has_more: bool,
    ids: HashSet<String>,
}

impl Transcript {
    pub fn from_page(page: Page) -> Transcript {
        let mut t = Transcript {
            has_more: page.has_more,
            ..Transcript::default()
        };
        t.merge_latest(page.messages);
        t
    }

    /// The `before` cursor of the next older page.
    pub fn oldest_id(&self) -> Option<&str> {
        self.messages.first().map(|m| m.id.as_str())
    }

    /// Puts an older page in front; messages already held are skipped. Returns how many were new.
    pub fn prepend_older(&mut self, page: Page) -> usize {
        let mut fresh: Vec<Message> = page
            .messages
            .into_iter()
            .filter(|m| self.ids.insert(m.id.clone()))
            .collect();
        let added = fresh.len();
        // A page that brings nothing new must not be asked for again.
        self.has_more = page.has_more && added > 0;
        fresh.append(&mut self.messages);
        self.messages = fresh;
        added
    }

    /// Takes a freshly read latest page. It is merged when it reaches what is already held;
    /// otherwise more arrived than one page carries, and it replaces the transcript so no hole
    /// is left in the middle.
    pub fn refresh(&mut self, page: Page) {
        if page.has_more && !page.messages.iter().any(|m| self.ids.contains(&m.id)) {
            *self = Transcript::from_page(page);
        } else {
            self.merge_latest(page.messages);
        }
    }

    /// Takes newer or changed messages: one already held is replaced in place, a new one is
    /// appended.
    pub fn merge_latest(&mut self, newer: Vec<Message>) {
        for message in newer {
            if self.ids.insert(message.id.clone()) {
                self.messages.push(message);
            } else if let Some(held) = self.messages.iter_mut().rev().find(|m| m.id == message.id) {
                *held = message;
            }
        }
    }
}

/// What a tool card's one line says: the tool, the server it belongs to (MCP tools), and the
/// command, path or query it was about.
#[derive(Debug, PartialEq)]
pub struct ToolLine {
    pub name: String,
    pub server: String,
    pub brief: String,
}

pub fn tool_line(call: &ToolCall) -> ToolLine {
    let arguments = object(&call.arguments);
    let field = |key: &str| arguments.get(key).and_then(Value::as_str);
    if call.tool_name == "call_mcp_tool"
        && let Some(tool) = field("ToolName")
    {
        return ToolLine {
            name: tool.to_owned(),
            server: field("ServerName").unwrap_or("").to_owned(),
            brief: arguments
                .get("Arguments")
                .map(tool_brief)
                .unwrap_or_default(),
        };
    }
    let (server, name) = call
        .tool_name
        .strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
        .unwrap_or(("", &call.tool_name));
    ToolLine {
        name: name.to_owned(),
        server: server.to_owned(),
        brief: tool_brief(&call.arguments),
    }
}

/// Arguments as an object; some engines store them as a JSON string.
fn object(arguments: &Value) -> Cow<'_, Value> {
    match arguments {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(v) if v.is_object() => Cow::Owned(v),
            _ => Cow::Borrowed(arguments),
        },
        other => Cow::Borrowed(other),
    }
}

/// The one-line gist of a tool call's arguments.
pub fn tool_brief(arguments: &Value) -> String {
    // Matched without case: engines spell them `path`, `Path` or `AbsolutePath`.
    const KEYS: [&str; 16] = [
        "command",
        "commandline",
        "file_path",
        "absolutepath",
        "targetfile",
        "path",
        "pattern",
        "query",
        "url",
        "description",
        "title",
        "name",
        "skill",
        "prompt",
        "content",
        "message",
    ];
    let arguments = object(arguments);
    let map = match arguments.as_ref() {
        Value::Object(map) => map,
        Value::String(s) => return one_line(s),
        _ => return String::new(),
    };
    let known = KEYS.iter().find_map(|wanted| {
        map.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(wanted))
            .and_then(|(_, v)| v.as_str())
            .filter(|s| !s.trim().is_empty())
    });
    match known {
        Some(value) => one_line(value),
        // Without its name a lone value says little ("updated_at").
        None => map
            .iter()
            .find_map(|(k, v)| match v {
                Value::String(v) => Some(one_line(&format!("{k}: {v}"))),
                Value::Array(items) => Some(format!("{} {k}", items.len())),
                _ => None,
            })
            .unwrap_or_default(),
    }
}

/// The first non-blank line, cut to a length no card can show more of.
fn one_line(s: &str) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    line.chars().take(240).collect()
}
