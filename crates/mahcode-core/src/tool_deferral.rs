//! Contracts for tools whose schemas are loaded on demand.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use crate::tool::{AsyncTool, BoxFuture};

/// Search the tools that are not loaded up front.
pub const TOOL_SEARCH: &str = "tool_search";
/// Run a tool that is not loaded up front.
pub const TOOL_CALL: &str = "tool_call";

/// Opening marker of tool schemas inside a tool result.
pub const SCHEMAS_OPEN: &str = "<tool-schemas>";
/// Closing marker of tool schemas inside a tool result.
pub const SCHEMAS_CLOSE: &str = "</tool-schemas>";

/// Replace marked tool schemas with a short note, for summaries of a
/// transcript: schemas are reference material, not conversation.
pub fn strip_tool_schemas(output: &str) -> Cow<'_, str> {
    if !output.contains(SCHEMAS_OPEN) {
        return Cow::Borrowed(output);
    }
    let mut kept = String::new();
    let mut rest = output;
    while let Some(start) = rest.find(SCHEMAS_OPEN) {
        kept.push_str(&rest[..start]);
        kept.push_str("[tool schemas omitted]");
        let after = &rest[start..];
        rest = after
            .find(SCHEMAS_CLOSE)
            .map_or("", |end| &after[end + SCHEMAS_CLOSE.len()..]);
    }
    kept.push_str(rest);
    Cow::Owned(kept)
}

/// Why a [`ToolSource`] is asked for its tools, which decides how much it
/// re-reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// A tool is about to run: only known changes.
    Call,
    /// A search: re-list every server.
    Search,
    /// Something was not found or failed: re-read once, rate-limited.
    Miss,
}

/// Tools that can change while a session is running (external MCP servers).
pub trait ToolSource: Send + Sync {
    /// The tools as last listed.
    fn snapshot(&self) -> Vec<Arc<dyn AsyncTool>>;

    /// The current tools, re-reading as `reason` requires.
    fn refresh<'a>(&'a self, reason: Refresh) -> BoxFuture<'a, Vec<Arc<dyn AsyncTool>>>;
}

/// Name restrictions of a profile, applied to tools found later too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolPolicy {
    /// `None` allows every name.
    pub allowed: Option<HashSet<String>>,
    pub denied: HashSet<String>,
}

impl ToolPolicy {
    pub fn permits(&self, name: &str) -> bool {
        self.allowed.as_ref().is_none_or(|allowed| allowed.contains(name)) && !self.denied.contains(name)
    }
}

/// Marks a registry whose less used tools are loaded on demand.
#[derive(Clone, Default)]
pub struct OnDemandSettings {
    pub source: Option<Arc<dyn ToolSource>>,
    pub policy: ToolPolicy,
    /// Names sent with their schema, on top of the built-in set.
    pub pinned: HashSet<String>,
}
