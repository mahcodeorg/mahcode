//! Scrubbing of secret-bearing environment variables from child processes.
//!
//! The daemon process holds credentials (the API bearer token, provider API
//! keys, WireLLM keys). Every subprocess the agent can influence — the shell
//! tool, MCP stdio servers, helper binaries — would otherwise inherit them and
//! a model could simply `echo $MAHCODE_API_TOKEN`. This module decides which
//! inherited variables are sensitive and removes them from a child `Command`.
//!
//! Users can deliberately expose individual variables by listing their exact
//! names in `MAHCODE_TOOL_ENV_PASSTHROUGH` (comma-separated).
//!
//! Callers that set explicit variables on a command (for example an MCP server
//! configured with its own `env` map) must apply those *after* scrubbing; the
//! scrub only removes inherited values.

use std::ffi::{OsStr, OsString};

/// Env var listing names that must not be scrubbed (comma-separated).
pub const TOOL_ENV_PASSTHROUGH_VAR: &str = "MAHCODE_TOOL_ENV_PASSTHROUGH";

/// Exact variable names that are always considered sensitive.
const EXACT_SENSITIVE: &[&str] = &["MAHCODE_API_TOKEN", "WIRELLM_API_KEY", "MAHCODE_ORACLE"];

/// Vendor prefixes whose names containing `KEY` are sensitive.
const VENDOR_KEY_PREFIXES: &[&str] = &["OPENAI_", "ANTHROPIC_", "GEMINI_", "OPENROUTER_"];

/// Returns true when `name` looks like it carries a credential.
///
/// Matching is case-insensitive.
#[must_use]
pub fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    if EXACT_SENSITIVE.contains(&upper.as_str()) {
        return true;
    }
    if upper.ends_with("_API_KEY")
        || upper.ends_with("_API_TOKEN")
        || upper.ends_with("_ACCESS_TOKEN")
        || upper.contains("_SECRET")
        || upper.contains("_PASSWORD")
    {
        return true;
    }
    VENDOR_KEY_PREFIXES
        .iter()
        .any(|prefix| upper.starts_with(prefix) && upper[prefix.len()..].contains("KEY"))
}

/// Parses a passthrough list (`A,B , C`) into trimmed, upper-cased names.
#[must_use]
pub fn parse_passthrough(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_ascii_uppercase)
        .collect()
}

/// Selects the variable names from `vars` that should be removed, honouring
/// the `passthrough` allow-list (upper-cased names, see [`parse_passthrough`]).
#[must_use]
pub fn sensitive_names_in<I, K>(vars: I, passthrough: &[String]) -> Vec<OsString>
where
    I: IntoIterator<Item = K>,
    K: AsRef<OsStr>,
{
    vars.into_iter()
        .filter_map(|key| {
            let key = key.as_ref();
            // Non-UTF-8 names cannot match our ASCII patterns meaningfully;
            // check them lossily so odd encodings cannot smuggle secrets.
            let name = key.to_string_lossy();
            let upper = name.to_ascii_uppercase();
            (is_sensitive_env_name(&name) && !passthrough.contains(&upper))
                .then(|| key.to_os_string())
        })
        .collect()
}

/// Sensitive variable names present in the current process environment.
#[must_use]
pub fn sensitive_inherited_env_names() -> Vec<OsString> {
    let passthrough = std::env::var(TOOL_ENV_PASSTHROUGH_VAR)
        .map(|raw| parse_passthrough(&raw))
        .unwrap_or_default();
    sensitive_names_in(std::env::vars_os().map(|(key, _)| key), &passthrough)
}

/// Environment marker set on every tool subprocess (shell commands, MCP
/// servers). `mc relay pair` refuses to run when it is present — defense in
/// depth against an agent pairing a device on its own.
pub const TOOL_PROCESS_ENV: &str = "MAHCODE_TOOL_PROCESS";

/// Extension trait removing sensitive inherited variables from a command.
pub trait ScrubSensitiveEnv {
    /// Removes every sensitive variable inherited from the daemon environment.
    fn scrub_sensitive_env(&mut self) -> &mut Self;
}

impl ScrubSensitiveEnv for std::process::Command {
    fn scrub_sensitive_env(&mut self) -> &mut Self {
        for name in sensitive_inherited_env_names() {
            self.env_remove(name);
        }
        self
    }
}

impl ScrubSensitiveEnv for tokio::process::Command {
    fn scrub_sensitive_env(&mut self) -> &mut Self {
        for name in sensitive_inherited_env_names() {
            self.env_remove(name);
        }
        self
    }
}

#[cfg(test)]
#[path = "env_scrub_tests.rs"]
mod tests;

/// Set by the daemon on a Project Bot's engine CLI and forwarded by
/// `mahcode mcp serve`, so the daemon knows which session is calling.
pub const CALLER_SESSION_ENV: &str = "MAHCODE_SESSION_ID";
