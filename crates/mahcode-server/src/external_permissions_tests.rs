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

    let scoped = crate::scoped_tokens::issue(
        sid,
        &["permission_prompt"],
        crate::scoped_tokens::DEFAULT_SCOPED_TOKEN_TTL,
    );
    let expected_token = scoped.as_str().to_string();
    let relay_internal = crate::relay_client::RelayHandle::default();
    let file = McpConfigFile::write_for_session(sid, "http://127.0.0.1:4321/api/mcp", scoped)
        .expect("write mcp config");
    let path = file.path().to_path_buf();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(contents.contains(&format!("Bearer {expected_token}")));
    assert!(!contents.contains(relay_internal.internal_token()));
    let scope = crate::scoped_tokens::lookup(&expected_token)
        .expect("scoped token should be active while McpConfigFile lives");
    assert_eq!(scope.session_id, sid);
    assert_eq!(*scope.allowed_tools, ["permission_prompt".to_string()]);

    drop(file);
    assert!(!path.exists(), "dropping McpConfigFile must remove file");
    assert!(
        crate::scoped_tokens::lookup(&expected_token).is_none(),
        "dropping McpConfigFile must revoke its scoped token"
    );
}
