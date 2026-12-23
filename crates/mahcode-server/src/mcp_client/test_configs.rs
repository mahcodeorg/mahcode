//! Test builds' MCP configuration: `test-mcp.json` in the workspace.

use std::path::Path;

use serde_json::Value;

use super::{McpServerConfig, McpServerStatus, ServerTransport};

pub(super) fn read(workspace: &Path) -> (Vec<McpServerConfig>, Vec<McpServerStatus>) {
    let Ok(text) = std::fs::read_to_string(workspace.join("test-mcp.json")) else {
        let row = McpServerStatus {
            name: "<discovery>".into(),
            source: "test build".into(),
            status: "external MCP discovery is disabled in test builds".into(),
        };
        return (Vec::new(), vec![row]);
    };
    let parsed: Value = serde_json::from_str(&text).unwrap_or_default();
    let configs = parsed
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, server)| McpServerConfig {
            family: "test".into(),
            name: name.clone(),
            source: "test fixture".into(),
            project_local: server["project_local"].as_bool().unwrap_or(false),
            enabled: true,
            transport: ServerTransport::Http {
                url: server["url"].as_str().unwrap_or_default().to_string(),
                headers: Default::default(),
            },
        })
        .collect();
    (configs, Vec::new())
}
