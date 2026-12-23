//! How an engine CLI is told to register this daemon's `local-mahcode` MCP
//! server, for the Project Bot charter.

use crate::dispatch_external::ExternalEngineKind;

const DEFAULT_PORT: u16 = 4040;

/// The stdio launch of `mahcode mcp serve` that reaches this daemon. Every
/// field is fixed for the daemon's lifetime, so prompts stay byte-stable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpLaunch {
    /// Absolute path of the mahcode binary.
    pub bin: String,
    /// Daemon port, when it is not the default.
    pub port: Option<u16>,
    /// `MAHCODE_DATA_DIR`, when set.
    pub data_dir: Option<String>,
}

impl McpLaunch {
    /// Describe the running daemon.
    pub fn current() -> Self {
        let exe = std::env::current_exe()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "mahcode".to_string());
        Self {
            bin: installed_path(&exe).to_string(),
            port: crate::mcp_client::listen_port().filter(|port| *port != DEFAULT_PORT),
            data_dir: std::env::var("MAHCODE_DATA_DIR").ok().filter(|dir| !dir.is_empty()),
        }
    }

    /// The setup step for `engine`, phrased to complete "set it up: …".
    pub fn setup_instruction(&self, engine: ExternalEngineKind) -> String {
        let mut serve = format!("{} mcp serve", shell_word(&self.bin));
        if let Some(port) = self.port {
            serve.push_str(&format!(" --port {port}"));
        }
        let env = self
            .data_dir
            .as_ref()
            .map(|dir| shell_word(&format!("MAHCODE_DATA_DIR={dir}")));
        match engine {
            ExternalEngineKind::ClaudeCode => {
                let env = env.map(|env| format!(" -e {env}")).unwrap_or_default();
                format!(
                    "run `claude mcp add --scope user local-mahcode{env} -- {serve}` (it adds only this entry; leave other servers as they are)"
                )
            }
            ExternalEngineKind::Codex => {
                let env = env.map(|env| format!(" --env {env}")).unwrap_or_default();
                format!(
                    "run `codex mcp add local-mahcode{env} -- {serve}` (it adds only this entry; leave other servers as they are)"
                )
            }
            ExternalEngineKind::Antigravity => {
                let env = env.map(|env| format!(" --env {env}")).unwrap_or_default();
                format!(
                    "run `agy mcp add{env} local-mahcode -- {serve}` (it adds only this entry to `~/.gemini/config/mcp_config.json`; leave other servers as they are)"
                )
            }
        }
    }
}

/// Linux reports a replaced (reinstalled) running binary as `<path> (deleted)`;
/// the path itself is where the new build now lives.
fn installed_path(exe: &str) -> &str {
    exe.strip_suffix(" (deleted)").unwrap_or(exe)
}

/// Quote `word` for a POSIX shell only when it needs it.
fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-=:+@".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
#[path = "bot_mcp_setup_tests.rs"]
mod tests;
