use std::sync::{Arc, Mutex};

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError, ToolRegistry};
use mahcode_core::tool_deferral::{
    OnDemandSettings, Refresh, ToolSource, strip_tool_schemas,
};
use mahcode_core::{MessageId, SessionId, ToolCall, ToolResult};
use serde_json::{Value, json};

use super::{ALWAYS_LOADED, OnDemand, apply, index_lines, schema, search};
use crate::subagent_tool_policy::filter_registry;

struct Fake(String, String);

impl AsyncTool for Fake {
    fn name(&self) -> &str {
        &self.0
    }
    fn description(&self) -> &str {
        &self.1
    }
    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {"title": {"type": "string"}, "count": {"type": "integer"}}, "required": ["title"]})
    }
    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let failed = !params["count"].is_null() && !params["count"].is_i64();
            Ok(ToolResult {
                call_id: call_id.into(),
                output: if failed { "bad count".into() } else { format!("ran {}", self.0) },
                is_error: failed,
                images: Vec::new(),
            })
        })
    }
}

fn fake(name: &str, description: &str) -> Arc<dyn AsyncTool> {
    Arc::new(Fake(name.into(), description.into()))
}

#[derive(Default)]
struct Source(Mutex<Vec<Arc<dyn AsyncTool>>>);

impl ToolSource for Source {
    fn snapshot(&self) -> Vec<Arc<dyn AsyncTool>> {
        self.0.lock().unwrap().clone()
    }
    fn refresh<'a>(&'a self, _reason: Refresh) -> BoxFuture<'a, Vec<Arc<dyn AsyncTool>>> {
        Box::pin(async move { self.snapshot() })
    }
}

/// `count` deferrable tools whose definitions are about `size` characters.
fn registry(count: usize, size: usize, source: Option<Arc<Source>>) -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    registry.register(fake("read", "Read a file"));
    for index in 0..count {
        registry.register(fake(&format!("mcp__x__tool_{index:03}"), &"d".repeat(size)));
    }
    registry.set_on_demand(OnDemandSettings {
        source: source.map(|s| s as Arc<dyn ToolSource>),
        policy: Default::default(),
        pinned: Default::default(),
    });
    registry
}

fn advertised(registry: &ToolRegistry) -> Vec<String> {
    let mut names: Vec<String> = registry.definitions().into_iter().map(|d| d.name).collect();
    names.sort();
    names
}

async fn run(
    on_demand: &OnDemand,
    registry: &ToolRegistry,
    name: &str,
    arguments: Value,
) -> Result<ToolResult, ToolError> {
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), std::env::temp_dir());
    let mut calls = [ToolCall { id: "c".into(), name: name.into(), arguments }];
    on_demand.resolve(registry, &mut calls);
    on_demand.execute(registry, &ctx, &calls[0]).await
}

#[test]
fn few_tools_are_sent_directly_and_many_are_deferred() {
    let (small, none) = apply(registry(3, 100, None));
    assert_eq!(advertised(&small).len(), 4);
    assert!(none.is_none());

    let (large, deferred) = apply(registry(3, 3_000, None));
    assert_eq!(advertised(&large), ["read", "tool_call", "tool_search"]);
    assert!(deferred.unwrap().index().contains("mcp__x__: tool_000, tool_001, tool_002"));
}

#[test]
fn a_live_source_keeps_search_available_below_the_threshold() {
    let (registry, on_demand) = apply(registry(1, 10, Some(Arc::default())));
    assert_eq!(advertised(&registry), ["mcp__x__tool_000", "read", "tool_call", "tool_search"]);
    assert_eq!(on_demand.unwrap().index(), "");
}

#[test]
fn the_index_is_sorted_and_capped_by_collapsing_the_largest_servers() {
    let mut names: Vec<String> = (0..200).map(|i| format!("mcp__big__tool_{i:03}")).collect();
    names.extend(["agents".to_string(), "mcp__small__one".to_string()]);
    names.sort();
    let lines = index_lines(&names, 500);
    assert_eq!(lines, "built-in: agents\nmcp__big__: 200 tools\nmcp__small__: one");
    assert_eq!(lines, index_lines(&names, 500));
}

fn definitions(tools: &[(&str, &str)]) -> Vec<mahcode_core::ToolDefinition> {
    tools.iter().map(|(n, d)| fake(n, d).definition()).collect()
}

#[test]
fn search_ranks_names_over_descriptions_and_forgives_typos() {
    let tools = definitions(&[
        ("mcp__gh__create_issue", "Open a ticket"),
        ("mcp__mail__send", "Send an email about an issue"),
        ("web_crawl", "Fetch many pages"),
    ]);
    assert_eq!(search::rank("issue", &tools), [0, 1]);
    assert_eq!(search::rank("creat isue", &tools)[0], 0);
    assert_eq!(search::rank("emial", &tools), [1]);
    assert_eq!(search::rank("weather forecast", &tools), Vec::<usize>::new());
    assert_eq!(search::closest("web_crawk", ["web_crawl", "read"].into_iter()), ["web_crawl"]);
}

#[tokio::test]
async fn select_takes_names_short_names_and_servers() {
    let (registry, on_demand) = apply(registry(12, 1_000, None));
    let on_demand = on_demand.unwrap();
    let search = |query: &'static str| run(&on_demand, &registry, "tool_search", json!({"query": query}));
    // `tool_search` is a registry tool, so it runs without the catalog.
    let by_name = search("select:mcp__x__tool_001,tool_002,nope").await.unwrap().output;
    assert!(by_name.contains("\"mcp__x__tool_001\"") && by_name.contains("\"mcp__x__tool_002\""));
    assert!(by_name.contains("No tool matches 'nope'"));
    let server = search("server:x").await.unwrap().output;
    assert!(server.contains("\"mcp__x__tool_009\""));
    assert!(server.contains("Also selected, search them by name for schemas: mcp__x__tool_010, mcp__x__tool_011"));
    assert_eq!(strip_tool_schemas(&server).matches("parameters").count(), 0);
}

#[tokio::test]
async fn calls_reach_deferred_tools_and_bad_arguments_return_the_schema() {
    let (registry, on_demand) = apply(registry(3, 3_000, None));
    let on_demand = on_demand.unwrap();
    for name in ["mcp__x__tool_001", "tool_001"] {
        let ran = run(&on_demand, &registry, name, json!({"title": "t"})).await.unwrap();
        assert_eq!(ran.output, "ran mcp__x__tool_001");
    }
    let wrapped = json!({"name": "mcp__x__tool_002", "arguments": "{\"title\":\"t\"}"});
    assert_eq!(run(&on_demand, &registry, "tool_call", wrapped).await.unwrap().output, "ran mcp__x__tool_002");

    let missing = run(&on_demand, &registry, "mcp__x__tool_001", json!({})).await.unwrap_err();
    assert!(missing.to_string().contains("missing required argument 'title'"));
    assert!(missing.to_string().contains("<tool-schemas>"));
    let wrong = run(&on_demand, &registry, "mcp__x__tool_001", json!({"title": "t", "count": "3"})).await.unwrap();
    assert!(wrong.is_error && wrong.output.contains("argument 'count' must be integer"), "{}", wrong.output);
    let malformed = run(&on_demand, &registry, "tool_call", json!({})).await.unwrap_err();
    assert!(malformed.to_string().contains("needs `name`"));
    assert!(schema::unwrap_call(&json!({"name": "tool_call"})).is_none());
}

#[tokio::test]
async fn a_denylist_also_covers_tools_that_appear_later() {
    let source = Arc::new(Source::default());
    source.0.lock().unwrap().push(fake("mcp__x__blocked", "denied tool"));
    let mut base = registry(3, 3_000, Some(Arc::clone(&source)));
    base.register(fake("mcp__x__blocked", "denied tool"));
    let denied = ["mcp__x__blocked".to_string()];
    let (registry, on_demand) = apply(filter_registry(&base, None, None, Some(&denied)).unwrap());
    let on_demand = on_demand.unwrap();
    source.0.lock().unwrap().push(fake("mcp__x__late", "arrived later"));

    assert!(!on_demand.index().contains("blocked"));
    let found = run(&on_demand, &registry, "tool_search", json!({"query": "select:mcp__x__blocked,mcp__x__late"}))
        .await
        .unwrap()
        .output;
    assert!(found.contains("No tool matches 'mcp__x__blocked'"), "{found}");
    assert!(found.contains("\"mcp__x__late\""));
    let refused = run(&on_demand, &registry, "mcp__x__blocked", json!({"title": "t"})).await;
    assert!(matches!(refused, Err(ToolError::NotFound(_))));
}

#[test]
fn the_charter_tools_are_always_loaded() {
    for name in ["create_session", "get_models", "create_automation", "memory_search", "memory_remember"] {
        assert!(ALWAYS_LOADED.contains(&format!("mcp__local-mahcode__{name}").as_str()), "{name}");
    }
}
