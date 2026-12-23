//! The `tool_search` and `tool_call` tools.

use std::collections::BTreeMap;
use std::sync::Arc;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::tool_deferral::{Refresh, TOOL_CALL, TOOL_SEARCH};
use mahcode_core::{ToolDefinition, ToolResult};
use serde_json::{Value, json};

use super::{Catalog, schema_block, search};

const DEFAULT_MATCHES: usize = 5;
const MAX_MATCHES: usize = 10;

pub(super) struct ToolSearchTool(pub(super) Arc<Catalog>);

struct Found {
    matches: Vec<ToolDefinition>,
    /// Selected tools beyond the schema limit.
    more: Vec<String>,
    unknown: Vec<String>,
}

fn find(query: &str, limit: usize, tools: &BTreeMap<String, Arc<dyn AsyncTool>>) -> Found {
    let definitions: Vec<ToolDefinition> = tools.values().map(|t| t.definition()).collect();
    let mut found = Found { matches: Vec::new(), more: Vec::new(), unknown: Vec::new() };
    let exact = query
        .strip_prefix("select:")
        .or_else(|| query.strip_prefix("server:").map(|_| query));
    let Some(exact) = exact else {
        found.matches = search::rank(query, &definitions)
            .into_iter()
            .take(limit)
            .map(|index| definitions[index].clone())
            .collect();
        return found;
    };
    let mut names: Vec<String> = Vec::new();
    for wanted in exact.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let server = wanted.strip_prefix("server:").unwrap_or(wanted);
        let of_server: Vec<String> = tools
            .keys()
            .filter(|name| search::server_of(name) == server)
            .cloned()
            .collect();
        if tools.contains_key(wanted) {
            names.push(wanted.to_string());
        } else if !of_server.is_empty() {
            names.extend(of_server);
        } else if let Some(full) = search::full_name(wanted, tools.keys().map(String::as_str)) {
            names.push(full);
        } else {
            found.unknown.push(wanted.to_string());
        }
    }
    names.dedup();
    for name in names {
        if found.matches.len() < MAX_MATCHES {
            found.matches.push(tools[&name].definition());
        } else {
            found.more.push(name);
        }
    }
    found
}

impl ToolSearchTool {
    async fn search(&self, query: &str, limit: usize) -> String {
        let mut tools = self.0.tools(Refresh::Search).await;
        let mut found = find(query, limit, &tools);
        if found.matches.is_empty() || !found.unknown.is_empty() {
            tools = self.0.tools(Refresh::Miss).await;
            found = find(query, limit, &tools);
        }
        let mut parts = Vec::new();
        if !found.matches.is_empty() {
            parts.push(format!("{}\nRun one with {TOOL_CALL}(name, arguments).", schema_block(&found.matches)));
        }
        if !found.more.is_empty() {
            parts.push(format!("Also selected, search them by name for schemas: {}", found.more.join(", ")));
        }
        let wanted = if found.matches.is_empty() && found.unknown.is_empty() {
            vec![query.to_string()]
        } else {
            found.unknown
        };
        for name in wanted {
            let close = search::closest(&name, tools.keys().map(String::as_str));
            let close = if close.is_empty() { "none".to_string() } else { close.join(", ") };
            parts.push(format!("No tool matches '{name}'. Closest names: {close}."));
        }
        parts.join("\n")
    }
}

impl AsyncTool for ToolSearchTool {
    fn name(&self) -> &str {
        TOOL_SEARCH
    }

    fn description(&self) -> &str {
        "Find tools whose schemas are not loaded and get their definitions. `query` is keywords (fuzzy over names and descriptions), \
         `select:name1,name2` for exact names, or `server:<name>` for one MCP server. It reads the live catalog: MCP servers and \
         tools added or changed during this chat are found right away, with no reload or new chat. Then use tool_call."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_MATCHES, "description": "Default 5." }
            },
            "required": ["query"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let query = params["query"].as_str().map(str::trim).filter(|q| !q.is_empty());
            let Some(query) = query else {
                return Err(ToolError::InvalidArguments("`query` is required".into()));
            };
            let limit = params["limit"]
                .as_u64()
                .map_or(DEFAULT_MATCHES, |n| (n as usize).clamp(1, MAX_MATCHES));
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: self.search(query, limit).await,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

/// Only a malformed wrapper reaches this: the runner runs valid ones as the
/// tool they name.
pub(super) struct ToolCallTool;

impl AsyncTool for ToolCallTool {
    fn name(&self) -> &str {
        TOOL_CALL
    }

    fn description(&self) -> &str {
        "Run a tool that is listed under \"More tools\" or was found with tool_search."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Full tool name." },
                "arguments": { "type": "object", "description": "Arguments matching the tool's schema." }
            },
            "required": ["name"]
        })
    }

    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        _call_id: &'a str,
        _params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async {
            Err(ToolError::InvalidArguments(
                "tool_call needs `name` (the tool to run) and `arguments` (an object)".into(),
            ))
        })
    }
}
