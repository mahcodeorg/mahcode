//! A chat's loaded messages, how pages merge into them, and the one line a tool call gets.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::types::{Message, Page, Role, ToolCall};

/// The loaded part of one chat, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    pub messages: Vec<Message>,
    /// Older messages exist on the daemon.
    pub has_more: bool,
    ids: HashSet<String>,
    /// Steps known only from the live stream so far.
    live: HashSet<String>,
    /// Count of older messages prepended at the front (excluded from session token totals).
    prepended_count: usize,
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

    /// Messages loaded from the latest window or live stream (excluding prepended older pages).
    pub fn usage_messages(&self) -> &[Message] {
        &self.messages[self.prepended_count.min(self.messages.len())..]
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
        self.prepended_count += added;
        fresh.append(&mut self.messages);
        self.messages = fresh;
        added
    }

    /// Takes a freshly read latest page. It is merged when it reaches what is already held;
    /// otherwise more arrived than one page carries, and it replaces the transcript so no hole
    /// is left in the middle. The page's order is the daemon's, so it wins over the order in
    /// which messages were heard of here.
    ///
    /// While `running`, a stored copy of a step that is still streaming lags behind what was
    /// received, so the longer text of the two is kept until the turn ends.
    pub fn refresh(&mut self, mut page: Page, running: bool) {
        let reaches = page.messages.iter().any(|m| self.ids.contains(&m.id));
        if page.has_more && !reaches && self.live.is_empty() {
            *self = Transcript::from_page(page);
            return;
        }
        let stored: HashSet<&str> = page.messages.iter().map(|m| m.id.as_str()).collect();
        let at = self
            .messages
            .iter()
            .position(|m| stored.contains(m.id.as_str()) || self.live.contains(&m.id))
            .unwrap_or(self.messages.len());
        let tail = self.messages.split_off(at);
        let mut held_tail = HashMap::new();
        let mut rest = Vec::new();
        for m in tail {
            if stored.contains(m.id.as_str()) {
                // Taken out, to be put back in the page's order.
                self.ids.remove(&m.id);
                held_tail.insert(m.id.clone(), m);
            } else if running || !self.live.contains(&m.id) {
                rest.push(m);
            } else {
                // A streamed step the daemon did not keep.
                self.ids.remove(&m.id);
                self.live.remove(&m.id);
            }
        }
        if !reaches && page.has_more {
            // Nothing older can be joined to this page without a hole.
            self.messages.clear();
            self.prepended_count = 0;
            self.ids = rest.iter().map(|m| m.id.clone()).collect();
            self.has_more = true;
        } else if self.messages.is_empty() && !reaches {
            self.has_more = page.has_more;
        }
        for m in &mut page.messages {
            if running
                && m.role == Role::Assistant
                && let Some(held) = held_tail.get(&m.id)
            {
                keep_longer(m, held);
            }
            self.live.remove(&m.id);
        }
        self.merge_latest(std::mem::take(&mut page.messages));
        self.messages.append(&mut rest);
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

    /// Fills in where the held message `id` came from. What is already known stays.
    pub fn fill_origin(
        &mut self,
        id: &str,
        origin_session_id: Option<String>,
        origin_title: Option<String>,
        via: Option<String>,
    ) {
        if let Some(held) = self.messages.iter_mut().rev().find(|m| m.id == id) {
            held.origin_session_id = held.origin_session_id.take().or(origin_session_id);
            held.origin_title = held.origin_title.take().or(origin_title);
            held.via = held.via.take().or(via);
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// The streaming step `id`, started at the end if this is the first thing heard of it.
    pub fn step_mut(&mut self, id: &str, now: &str) -> &mut Message {
        let at = self.messages.iter().rposition(|m| m.id == id);
        let at = at.unwrap_or_else(|| {
            self.ids.insert(id.to_owned());
            self.live.insert(id.to_owned());
            self.messages.push(Message {
                id: id.to_owned(),
                role: Role::Assistant,
                created_at: now.to_owned(),
                ..Message::default()
            });
            self.messages.len() - 1
        });
        &mut self.messages[at]
    }

    /// Records what a tool call returned; `false` when the call is not held.
    pub fn complete_tool(&mut self, call_id: &str, is_error: bool, output: Option<&str>) -> bool {
        let call = self
            .messages
            .iter_mut()
            .rev()
            .flat_map(|m| m.tool_calls.iter_mut())
            .find(|c| c.id == call_id);
        let Some(call) = call else {
            return false;
        };
        call.is_error = is_error;
        call.result = Some(output.unwrap_or("").to_owned());
        true
    }
}

/// Lets `stored` keep whatever `held` has more of.
fn keep_longer(stored: &mut Message, held: &Message) {
    if held.content.len() > stored.content.len() {
        stored.content.clone_from(&held.content);
    }
    if held.thinking.as_ref().map_or(0, String::len)
        > stored.thinking.as_ref().map_or(0, String::len)
    {
        stored.thinking.clone_from(&held.thinking);
    }
    for call in &held.tool_calls {
        match stored.tool_calls.iter_mut().find(|c| c.id == call.id) {
            Some(theirs) if theirs.result.is_none() => theirs.clone_from(call),
            Some(_) => {}
            None => stored.tool_calls.push(call.clone()),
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
