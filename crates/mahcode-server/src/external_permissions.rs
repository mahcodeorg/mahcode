//! External-engine permission CLI flags and per-launch `--mcp-config` writer.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mahcode_core::{PermissionMode, SessionId};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::AppState;
use crate::dispatch_external::ExternalEngineKind;
use crate::scoped_tokens::{DEFAULT_SCOPED_TOKEN_TTL, ScopedToken};

/// HTTP header carrying the calling session id on loopback MCP requests.
pub const MCP_SESSION_HEADER: &str = "X-Mahcode-Session-Id";

/// Build the CLI permission flags for an external engine launch.
pub fn permission_args(
    engine: ExternalEngineKind,
    mode: PermissionMode,
    mcp_config_path: Option<&Path>,
) -> Vec<String> {
    match engine {
        ExternalEngineKind::ClaudeCode => match mode {
            PermissionMode::FullAccess => vec!["--dangerously-skip-permissions".to_string()],
            PermissionMode::AcceptEdits => {
                claude_prompt_args("acceptEdits", mcp_config_path)
            }
            PermissionMode::Ask => claude_prompt_args("default", mcp_config_path),
        },
        ExternalEngineKind::Codex => match mode {
            PermissionMode::FullAccess => {
                vec!["--dangerously-bypass-approvals-and-sandbox".to_string()]
            }
            PermissionMode::AcceptEdits => {
                vec!["--sandbox".to_string(), "workspace-write".to_string()]
            }
            PermissionMode::Ask => {
                tracing::warn!(
                    "codex does not support interactive ask permission mode; falling back to accept-edits"
                );
                vec!["--sandbox".to_string(), "workspace-write".to_string()]
            }
        },
        ExternalEngineKind::Antigravity => vec!["--dangerously-skip-permissions".to_string()],
    }
}

fn claude_prompt_args(claude_mode: &str, mcp_config_path: Option<&Path>) -> Vec<String> {
    let mut args = vec![
        "--permission-mode".to_string(),
        claude_mode.to_string(),
        "--permission-prompt-tool".to_string(),
        "mcp__mahcode__permission_prompt".to_string(),
    ];
    if let Some(path) = mcp_config_path {
        args.push("--mcp-config".to_string());
        args.push(path.display().to_string());
    }
    args
}

/// Construct the `--mcp-config` JSON payload pointing Claude Code at the
/// daemon's loopback `/api/mcp` endpoint with scoped bearer auth and session id.
pub fn claude_mcp_config_json(
    session_id: SessionId,
    mcp_url: &str,
    bearer_token: &str,
) -> Value {
    json!({
        "mcpServers": {
            "mahcode": {
                "type": "http",
                "url": mcp_url,
                "headers": {
                    "Authorization": format!("Bearer {bearer_token}"),
                    MCP_SESSION_HEADER: session_id.to_string(),
                }
            }
        }
    })
}

/// RAII wrapper around a per-launch `0600` `--mcp-config` JSON file and its
/// accompanying [`ScopedToken`] guard. Dropping it deletes the file and
/// revokes the token together at the end of the turn.
pub(crate) struct McpConfigFile {
    path: PathBuf,
    _token: ScopedToken,
}

impl Drop for McpConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl McpConfigFile {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn write_for_session(
        session_id: SessionId,
        mcp_url: &str,
        token: ScopedToken,
    ) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "mahcode-mcp-{session_id}-{}.json",
            Uuid::new_v4()
        ));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        let payload = claude_mcp_config_json(session_id, mcp_url, token.as_str());
        Self::write(path, &mut file, &payload, token)
    }

    /// The config of a restricted session: exactly `servers`, plus mahcode's
    /// own under `local-mahcode` when the daemon's port is known.
    pub(crate) fn write_restricted(
        session_id: SessionId,
        mut servers: serde_json::Map<String, Value>,
        mcp: Option<(String, ScopedToken)>,
    ) -> std::io::Result<Self> {
        let path = std::env::temp_dir()
            .join(format!("mahcode-mcp-{session_id}-{}.json", Uuid::new_v4()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        let token = match mcp {
            Some((url, token)) => {
                let mut own = claude_mcp_config_json(session_id, &url, token.as_str());
                servers.insert("local-mahcode".into(), own["mcpServers"]["mahcode"].take());
                token
            }
            None => crate::scoped_tokens::issue(session_id, &[], Duration::ZERO),
        };
        Self::write(path, &mut file, &json!({ "mcpServers": servers }), token)
    }

    fn write(
        path: PathBuf,
        file: &mut std::fs::File,
        payload: &Value,
        token: ScopedToken,
    ) -> std::io::Result<Self> {
        let encoded = serde_json::to_vec(&payload)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        file.write_all(&encoded)?;
        file.flush()?;
        Ok(Self {
            path,
            _token: token,
        })
    }
}

/// Prepare a per-launch `--mcp-config` file when Claude Code runs in
/// `ask` or `accept-edits` mode and the daemon's loopback port is known.
///
/// Issues a short-lived [`ScopedToken`] restricted to `session_id` and the
/// `permission_prompt` tool, written to a `0600` temp file. Dropping the
/// returned [`McpConfigFile`] guard deletes the file and revokes the token
/// at the end of the turn.
pub(crate) fn prepare_claude_mcp_config(
    _state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    mode: PermissionMode,
) -> Option<McpConfigFile> {
    if engine != ExternalEngineKind::ClaudeCode || mode == PermissionMode::FullAccess {
        return None;
    }
    let port = crate::mcp_client::listen_port()?;
    let url = format!("http://127.0.0.1:{port}/api/mcp");
    let token = crate::scoped_tokens::issue(
        session_id,
        &["permission_prompt"],
        DEFAULT_SCOPED_TOKEN_TTL,
    );
    match McpConfigFile::write_for_session(session_id, &url, token) {
        Ok(file) => Some(file),
        Err(err) => {
            tracing::warn!(%session_id, error = %err, "failed to write per-launch mcp-config");
            None
        }
    }
}
