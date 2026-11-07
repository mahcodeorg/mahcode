use std::collections::HashSet;
use std::path::Path;

use super::{
    McpServerConfig, McpServerStatus, ServerTransport, read_claude_project_servers,
    read_json_source, read_jsonc_source, read_toml_source,
};

fn read_fixture(
    path: &Path,
    source: &str,
    parser: impl FnOnce(
        &Path,
        &mut Vec<McpServerConfig>,
        &mut Vec<McpServerStatus>,
        &mut HashSet<String>,
    ),
) -> Vec<McpServerConfig> {
    let mut configs = Vec::new();
    let mut statuses = Vec::new();
    parser(path, &mut configs, &mut statuses, &mut HashSet::new());
    assert!(
        statuses.is_empty(),
        "unexpected parser statuses for {source}: {statuses:?}"
    );
    configs
}

#[test]
fn parses_mahcode_project_json_server() {
    let dir = tempfile::tempdir().unwrap();
    let mc_dir = dir.path().join(".mc");
    std::fs::create_dir(&mc_dir).unwrap();
    let path = mc_dir.join("mcp.json");
    std::fs::write(
        &path,
        r#"
{
  // comment in jsonc
  "mcpServers": {
    "okxbox": {
      "command": "python3",
      "args": ["-m", "okxbox_mcp"],
      "env": { "PORT": "8080" }
    }
  }
}
"#,
    )
    .unwrap();
    let configs = read_fixture(&path, "mahcode", |p, c, s, seen| {
        read_json_source(p, "mahcode project", None, &[], c, s, seen)
    });
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].name, "okxbox");
    assert_eq!(configs[0].family, "mahcode");
    assert!(configs[0].project_local);
    assert!(
        matches!(&configs[0].transport, ServerTransport::Stdio { command, args, env, .. } if command == "python3" && args == &["-m", "okxbox_mcp"] && env.get("PORT").is_some_and(|v| v == "8080"))
    );
}

#[test]
fn parses_codex_project_toml_stdio_server() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(
        &path,
        r#"
[mcp_servers.files]
command = "uvx"
args = ["mcp-server-filesystem", "."]
enabled = true
"#,
    )
    .unwrap();
    let configs = read_fixture(&path, "codex", |p, c, s, seen| {
        read_toml_source(p, "codex project", c, s, seen)
    });
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].name, "files");
    assert!(configs[0].project_local);
    assert!(
        matches!(&configs[0].transport, ServerTransport::Stdio { command, args, .. } if command == "uvx" && args == &["mcp-server-filesystem", "."])
    );

    let remote = dir.path().join("remote.toml");
    std::fs::write(
        &remote,
        "[mcp_servers.remote]\nurl='http://127.0.0.1:7331/mcp'\nhttp_headers={X-Test='configured'}\n",
    )
    .unwrap();
    let remote_configs = read_fixture(&remote, "codex", |p, c, s, seen| {
        read_toml_source(p, "codex global", c, s, seen)
    });
    assert!(
        matches!(&remote_configs[0].transport, ServerTransport::Http { headers, .. } if headers.get("X-Test").is_some_and(|v| v == "configured"))
    );
    assert!(!remote_configs[0].project_local);
}

#[test]
fn parses_opencode_jsonc_local_and_remote_servers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("opencode.jsonc");
    std::fs::write(&path, r#"{
  // local server declaration
  "mcp": {
    "local": { "type": "local", "command": ["node", "server.js"], "environment": {"MODE":"test"} },
    "remote": { "type": "remote", "url": "http://127.0.0.1:7331/mcp", "headers": {"X-Test":"value"}, },
  }
}"#).unwrap();
    let configs = read_fixture(&path, "opencode", |p, c, s, seen| {
        read_jsonc_source(p, "opencode project", c, s, seen)
    });
    assert_eq!(configs.len(), 2);
    assert!(
        matches!(&configs[0].transport, ServerTransport::Stdio { command, args, env, .. } if command == "node" && args == &["server.js"] && env.get("MODE").is_some_and(|v| v == "test"))
    );
    assert!(
        matches!(&configs[1].transport, ServerTransport::Http { url, headers } if url == "http://127.0.0.1:7331/mcp" && headers.get("X-Test").is_some_and(|v| v == "value"))
    );
}

#[test]
fn parses_claude_project_and_user_scope_and_honors_disabled_servers() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let local = project.join(".mcp.json");
    std::fs::write(&local, r#"{"mcpServers":{"project-local":{"command":"node","args":["server.js"]},"off":{"command":"ignored","disabled":true}}}"#).unwrap();
    let configs = read_fixture(&local, "claude project", |p, c, s, seen| {
        read_json_source(p, "claude project", None, &[], c, s, seen)
    });
    assert_eq!(configs.len(), 2);
    let project_local = configs.iter().find(|c| c.name == "project-local").unwrap();
    let disabled = configs.iter().find(|c| c.name == "off").unwrap();
    assert!(
        matches!(&project_local.transport, ServerTransport::Stdio { command, args, .. } if command == "node" && args == &["server.js"])
    );
    assert!(!disabled.enabled);

    let user = dir.path().join(".claude.json");
    let project_key = std::fs::canonicalize(&project)
        .unwrap()
        .to_string_lossy()
        .to_string();
    std::fs::write(
        &user,
        serde_json::json!({
            "mcpServers": {"global": {"command":"global-mcp"}},
            "projects": {project_key: {"disabledMcpServers":["global"], "mcpServers": {"scoped": {"command":"scoped-mcp"}}}}
        })
        .to_string(),
    )
    .unwrap();
    let scoped = read_fixture(&user, "claude project override", |p, c, s, seen| {
        read_claude_project_servers(p, &project, c, s, seen)
    });
    assert_eq!(scoped.first().map(|c| c.name.as_str()), Some("scoped"));
    let global = read_fixture(&user, "claude user", |p, c, s, seen| {
        read_json_source(p, "claude user", None, &["global".to_owned()], c, s, seen)
    });
    assert_eq!(global.first().map(|c| c.name.as_str()), Some("global"));
    assert!(!global[0].enabled);
}

#[test]
fn same_vendor_project_server_wins_over_global_name_collision() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project.toml");
    let global = dir.path().join("global.toml");
    std::fs::write(&project, "[mcp_servers.github]\ncommand='project-github'\n").unwrap();
    std::fs::write(&global, "[mcp_servers.github]\ncommand='global-github'\n").unwrap();
    let mut configs = Vec::new();
    let mut statuses = Vec::new();
    let mut seen = HashSet::new();
    super::read_toml_source(
        &project,
        "codex project",
        &mut configs,
        &mut statuses,
        &mut seen,
    );
    super::read_toml_source(
        &global,
        "codex global",
        &mut configs,
        &mut statuses,
        &mut seen,
    );
    assert_eq!(configs.len(), 1);
    assert!(
        matches!(&configs[0].transport, ServerTransport::Stdio { command, .. } if command == "project-github")
    );
    assert!(
        statuses
            .iter()
            .any(|status| status.status.contains("shadowed"))
    );
}

#[test]
fn same_name_across_sources_is_shadowed_by_higher_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let codex = dir.path().join("config.toml");
    let claude = dir.path().join(".mcp.json");
    std::fs::write(&codex, "[mcp_servers.github]\ncommand='codex-github'\n").unwrap();
    std::fs::write(
        &claude,
        r#"{"mcpServers":{"github":{"command":"claude-github"}}}"#,
    )
    .unwrap();
    let mut configs = Vec::new();
    let mut statuses = Vec::new();
    let mut seen = HashSet::new();
    super::read_toml_source(
        &codex,
        "codex project",
        &mut configs,
        &mut statuses,
        &mut seen,
    );
    super::read_json_source(
        &claude,
        "claude project",
        None,
        &[],
        &mut configs,
        &mut statuses,
        &mut seen,
    );
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].name, "github");
    assert!(
        matches!(&configs[0].transport, ServerTransport::Stdio { command, .. } if command == "codex-github")
    );
    assert!(statuses.iter().any(|s| s.status.contains("shadowed")));
}

#[test]
fn unresolved_opencode_environment_reference_is_not_passed_as_a_literal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("opencode.json");
    std::fs::write(
        &path,
        r#"{"mcp":{"remote":{"type":"remote","url":"{env:MAHCODE_TEST_UNSET_19}/mcp"}}}"#,
    )
    .unwrap();
    let configs = read_fixture(&path, "opencode", |p, c, s, seen| {
        read_jsonc_source(p, "opencode project", c, s, seen)
    });
    assert!(
        matches!(&configs[0].transport, ServerTransport::Unsupported(message) if message.contains("unresolved environment"))
    );
}

#[test]
fn unsupported_sse_is_preserved_as_an_explicit_status_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".mcp.json");
    std::fs::write(
        &path,
        r#"{"mcpServers":{"old":{"type":"sse","url":"http://localhost/sse"}}}"#,
    )
    .unwrap();
    let configs = read_fixture(&path, "claude project", |p, c, s, seen| {
        read_json_source(p, "claude project", None, &[], c, s, seen)
    });
    assert!(
        matches!(&configs[0].transport, ServerTransport::Unsupported(message) if message.contains("SSE"))
    );
}
