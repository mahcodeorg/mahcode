use std::path::Path;

use mahcode_core::{PermissionMode, SessionId};

use crate::dispatch_external::ExternalEngineKind;
use crate::external_permissions::{McpConfigFile, claude_mcp_config_json, permission_args};

#[test]
fn permission_args_per_engine_and_mode() {
    let cfg = Path::new("/tmp/mcp.json");

    assert_eq!(
        permission_args(ExternalEngineKind::ClaudeCode, PermissionMode::FullAccess, Some(cfg)),
        vec!["--dangerously-skip-permissions"]
    );
    assert_eq!(
        permission_args(ExternalEngineKind::ClaudeCode, PermissionMode::AcceptEdits, Some(cfg)),
        vec![
            "--permission-mode",
            "acceptEdits",
            "--permission-prompt-tool",
            "mcp__mahcode__permission_prompt",
            "--mcp-config",
            "/tmp/mcp.json",
        ]
    );
    assert_eq!(
        permission_args(ExternalEngineKind::ClaudeCode, PermissionMode::Ask, Some(cfg)),
        vec![
            "--permission-mode",
            "default",
            "--permission-prompt-tool",
            "mcp__mahcode__permission_prompt",
            "--mcp-config",
            "/tmp/mcp.json",
        ]
    );

    assert_eq!(
        permission_args(ExternalEngineKind::Codex, PermissionMode::FullAccess, None),
        vec!["--dangerously-bypass-approvals-and-sandbox"]
    );
    assert_eq!(
        permission_args(ExternalEngineKind::Codex, PermissionMode::AcceptEdits, None),
        vec!["--sandbox", "workspace-write"]
    );
    // Ask falls back to accept-edits for Codex.
    assert_eq!(
        permission_args(ExternalEngineKind::Codex, PermissionMode::Ask, None),
        vec!["--sandbox", "workspace-write"]
    );
}

#[test]
fn claude_mcp_config_json_shape_and_file_permissions() {
    let sid = SessionId::new();
    let json = claude_mcp_config_json(sid, "http://127.0.0.1:4321/api/mcp", "secret-tok");
    assert_eq!(json["mcpServers"]["mahcode"]["type"], "http");
    assert_eq!(
        json["mcpServers"]["mahcode"]["url"],
        "http://127.0.0.1:4321/api/mcp"
    );
    assert_eq!(
        json["mcpServers"]["mahcode"]["headers"]["Authorization"],
        "Bearer secret-tok"
    );
    assert_eq!(
        json["mcpServers"]["mahcode"]["headers"]["X-Mahcode-Session-Id"],
        sid.to_string()
    );

    let file = McpConfigFile::write_for_session(sid, "http://127.0.0.1:4321/api/mcp", "secret-tok")
        .expect("write mcp config");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let contents = std::fs::read_to_string(file.path()).unwrap();
    assert!(contents.contains("Bearer secret-tok"));
}
