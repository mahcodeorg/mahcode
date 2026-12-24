//! On-demand tool loading: a request carries the schemas of the core tools
//! only, the rest are listed by name and reached through `tool_search` and
//! `tool_call`. Schemas are never added to the request's tool list, so it and
//! the system prompt stay byte-identical while the catalog is unchanged.
//!
//! The runner resolves a call to its real tool before anything sees it, so
//! permission prompts, transcripts and tool cards never show `tool_call`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use mahcode_core::tool::{AsyncTool, ToolContext, ToolError, ToolRegistry};
use mahcode_core::tool_deferral::{
    Refresh, SCHEMAS_CLOSE, SCHEMAS_OPEN, TOOL_CALL, TOOL_SEARCH, ToolPolicy, ToolSource,
};
use mahcode_core::{ToolCall, ToolDefinition, ToolResult};
use serde_json::{Value, json};

mod schema;
mod search;
mod tools;

/// Tools whose schemas are always sent: the coding tools and the few mahcode
/// tools used in most conversations (including those the bot charter and the
/// system prompt name).
pub const ALWAYS_LOADED: &[&str] = &[
    "read",
    "write",
    "edit",
    "patch",
    "shell",
    "process_output",
    "process_list",
    "process_kill",
    "glob",
    "grep",
    "todo",
    "question",
    "skill",
    "agents",
    "spawn_agent",
    "web_search",
    "web_fetch",
    "mcp__local-mahcode__create_session",
    "mcp__local-mahcode__send_message",
    "mcp__local-mahcode__get_models",
    "mcp__local-mahcode__create_automation",
    "mcp__local-mahcode__list_automations",
    "mcp__local-mahcode__memory_search",
    "mcp__local-mahcode__memory_remember",
];

/// Below this many characters of deferrable definitions, all are sent.
pub const DEFER_THRESHOLD_CHARS: usize = 6_000;
/// Cap of the name index; larger servers are then listed with a count.
pub const INDEX_CAP_CHARS: usize = 3_000;

/// The tools reachable beyond the ones a runner registry holds.
pub(crate) struct Catalog {
    /// Deferred tools that cannot change during a session.
    fixed: BTreeMap<String, Arc<dyn AsyncTool>>,
    source: Option<Arc<dyn ToolSource>>,
    policy: ToolPolicy,
    /// Every changeable name seen so far, to tell "removed" from "unknown".
    seen: Mutex<BTreeSet<String>>,
}

impl Catalog {
    /// Every reachable tool by name, re-reading the source as `reason` asks.
    async fn tools(&self, reason: Refresh) -> BTreeMap<String, Arc<dyn AsyncTool>> {
        let live = match &self.source {
            Some(source) => source.refresh(reason).await,
            None => Vec::new(),
        };
        self.merge(live)
    }

    fn snapshot(&self) -> BTreeMap<String, Arc<dyn AsyncTool>> {
        self.merge(self.source.as_ref().map(|s| s.snapshot()).unwrap_or_default())
    }

    fn merge(&self, live: Vec<Arc<dyn AsyncTool>>) -> BTreeMap<String, Arc<dyn AsyncTool>> {
        let mut all = self.fixed.clone();
        let mut seen = self.seen.lock().expect("tool name lock poisoned");
        for tool in live {
            if self.policy.permits(tool.name()) {
                seen.insert(tool.name().to_string());
                all.insert(tool.name().to_string(), tool);
            }
        }
        all
    }

    fn was_seen(&self, name: &str) -> bool {
        self.seen.lock().expect("tool name lock poisoned").contains(name)
    }

    async fn find(&self, name: &str, reason: Refresh) -> Option<Arc<dyn AsyncTool>> {
        match self.tools(reason).await.remove(name) {
            Some(tool) => Some(tool),
            None => self.tools(Refresh::Miss).await.remove(name),
        }
    }

    fn missing(&self, name: &str, available: &BTreeMap<String, Arc<dyn AsyncTool>>) -> ToolError {
        let what = if self.was_seen(name) { "is no longer available" } else { "does not exist" };
        let close = search::closest(name, available.keys().map(String::as_str));
        ToolError::NotFound(format!(
            "'{name}' {what}. Close matches: {}. Use {TOOL_SEARCH} to look again.",
            if close.is_empty() { "none".to_string() } else { close.join(", ") }
        ))
    }
}

/// The on-demand part of one runner's tools.
pub(crate) struct OnDemand {
    catalog: Arc<Catalog>,
    /// Names listed in the system prompt.
    deferred: Vec<String>,
}

fn size(definition: &ToolDefinition) -> usize {
    serde_json::to_string(definition).map_or(0, |text| text.len())
}

/// Split `registry` into what is sent and what is loaded on demand. Without
/// on-demand settings it is returned unchanged.
pub(crate) fn apply(mut registry: ToolRegistry) -> (ToolRegistry, Option<OnDemand>) {
    let Some(settings) = registry.on_demand().cloned() else {
        return (registry, None);
    };
    let live: BTreeSet<String> = settings
        .source
        .iter()
        .flat_map(|source| source.snapshot())
        .map(|tool| tool.name().to_string())
        .filter(|name| registry.has(name))
        .collect();
    let deferrable: Vec<ToolDefinition> = registry
        .definitions()
        .into_iter()
        .filter(|d| !ALWAYS_LOADED.contains(&d.name.as_str()) && !settings.pinned.contains(&d.name))
        .collect();
    let total: usize = deferrable.iter().map(size).sum();
    let candidates: Vec<String> = deferrable.into_iter().map(|d| d.name).collect();
    let defer = total >= DEFER_THRESHOLD_CHARS;
    // Under an allowlist nothing new can ever be permitted.
    let searchable = defer || (settings.source.is_some() && settings.policy.allowed.is_none());
    if !searchable && settings.source.is_none() {
        return (registry, None);
    }
    let mut fixed = BTreeMap::new();
    let mut deferred = Vec::new();
    if defer {
        for name in candidates {
            if let Some(tool) = registry.remove(&name) {
                if !live.contains(&name) {
                    fixed.insert(name.clone(), tool);
                }
                deferred.push(name);
            }
        }
    }
    deferred.sort();
    let catalog = Arc::new(Catalog {
        fixed,
        source: settings.source,
        policy: settings.policy,
        seen: Mutex::new(live),
    });
    if searchable {
        registry.register(Arc::new(tools::ToolSearchTool(Arc::clone(&catalog))));
        registry.register(Arc::new(tools::ToolCallTool));
    }
    (registry, Some(OnDemand { catalog, deferred }))
}

impl OnDemand {
    /// The system prompt section naming the deferred tools.
    pub(crate) fn index(&self) -> String {
        if self.deferred.is_empty() {
            return String::new();
        }
        format!(
            "# More tools\nThese tools are available but their schemas are not loaded: get them with `{TOOL_SEARCH}`, run them with `{TOOL_CALL}`. \
             Full names are the group prefix plus the name. Tools added during this chat are found by `{TOOL_SEARCH}` right away.\n{}",
            index_lines(&self.deferred, INDEX_CAP_CHARS)
        )
    }

    /// Turn `tool_call` wrappers and short names into the real calls.
    pub(crate) fn resolve(&self, registry: &ToolRegistry, calls: &mut [ToolCall]) {
        if calls.is_empty() {
            return;
        }
        let known = self.catalog.snapshot();
        for call in calls {
            if call.name == TOOL_CALL
                && let Some((name, arguments)) = schema::unwrap_call(&call.arguments)
            {
                call.name = name;
                call.arguments = arguments;
            }
            if !registry.has(&call.name)
                && !known.contains_key(&call.name)
                && let Some(full) = search::full_name(&call.name, known.keys().map(String::as_str))
            {
                call.name = full;
            }
        }
    }

    /// Run a resolved call.
    pub(crate) async fn execute(
        &self,
        registry: &ToolRegistry,
        ctx: &ToolContext,
        call: &ToolCall,
    ) -> Result<ToolResult, ToolError> {
        let name = call.name.as_str();
        if registry.has(name) && !self.catalog.was_seen(name) {
            return registry.execute(ctx, call).await;
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let Some(mut tool) = self.catalog.find(name, Refresh::Call).await else {
            let mut available = self.catalog.snapshot();
            for tool in registry.list() {
                available.insert(tool.name().to_string(), tool);
            }
            return Err(self.catalog.missing(name, &available));
        };
        let arguments = match &call.arguments {
            Value::Null => json!({}),
            other => other.clone(),
        };
        if !schema::blocking_problems(&tool.parameters_schema(), &arguments).is_empty() {
            // The schema may have changed since it was listed.
            tool = self.latest(name).await?;
            let problems = schema::blocking_problems(&tool.parameters_schema(), &arguments);
            if !problems.is_empty() {
                return Err(ToolError::InvalidArguments(explain(&problems, &tool)));
            }
        }
        match tool.execute(ctx, &call.id, arguments.clone()).await {
            Err(ToolError::InvalidArguments(message)) => {
                let tool = self.latest(name).await?;
                Err(ToolError::InvalidArguments(format!("{message}\n{}", explain(&[], &tool))))
            }
            Err(ToolError::ExecutionFailed(message)) => {
                let help = self.help_after_failure(name, &arguments).await?;
                Err(ToolError::ExecutionFailed(format!("{message}{help}")))
            }
            Ok(mut result) if result.is_error => {
                let help = self.help_after_failure(name, &arguments).await?;
                result.output.push_str(&help);
                Ok(result)
            }
            other => other,
        }
    }

    /// The tool as currently listed; an error once it is gone.
    async fn latest(&self, name: &str) -> Result<Arc<dyn AsyncTool>, ToolError> {
        let mut available = self.catalog.tools(Refresh::Miss).await;
        match available.remove(name) {
            Some(tool) => Ok(tool),
            None => Err(self.catalog.missing(name, &available)),
        }
    }

    /// The schema, when the arguments do not fit it.
    async fn help_after_failure(&self, name: &str, arguments: &Value) -> Result<String, ToolError> {
        let tool = self.latest(name).await?;
        let problems = schema::problems(&tool.parameters_schema(), arguments);
        Ok(if problems.is_empty() {
            String::new()
        } else {
            format!("\n{}", explain(&problems, &tool))
        })
    }
}

fn schema_block(definitions: &[ToolDefinition]) -> String {
    let lines: Vec<String> = definitions
        .iter()
        .filter_map(|d| serde_json::to_string(d).ok())
        .collect();
    format!("{SCHEMAS_OPEN}\n{}\n{SCHEMAS_CLOSE}", lines.join("\n"))
}

fn explain(problems: &[String], tool: &Arc<dyn AsyncTool>) -> String {
    let lead = if problems.is_empty() { String::new() } else { format!("{}. ", problems.join("; ")) };
    format!("{lead}The tool's definition:\n{}", schema_block(&[tool.definition()]))
}

/// `group prefix: names`, one line per server, largest groups reduced to a
/// count while over `cap`.
fn index_lines(names: &[String], cap: usize) -> String {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for name in names {
        let (prefix, short) = search::split_server(name);
        groups.entry(prefix).or_default().push(short);
    }
    let mut lines: Vec<(usize, String, String)> = groups
        .iter()
        .map(|(prefix, names)| {
            let label = if prefix.is_empty() { "built-in" } else { prefix };
            (
                names.len(),
                format!("{label}: {}", names.join(", ")),
                format!("{label}: {} tools", names.len()),
            )
        })
        .collect();
    let length = |lines: &[(usize, String, String)]| lines.iter().map(|l| l.1.len() + 1).sum::<usize>();
    while length(&lines) > cap {
        let Some(largest) = lines
            .iter_mut()
            .filter(|l| l.1 != l.2 && l.1.len() > l.2.len())
            .max_by_key(|l| l.1.len())
        else {
            break;
        };
        largest.1.clone_from(&largest.2);
    }
    lines.into_iter().map(|l| l.1).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
#[path = "on_demand_tests.rs"]
mod tests;
