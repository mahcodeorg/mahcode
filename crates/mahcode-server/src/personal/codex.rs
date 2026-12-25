//! Codex for a locked bot: its private `CODEX_HOME`
//! ([`super::engine_home`]) and flags.
//!
//! No shell, image viewer or other built-in tool that touches this computer; a
//! permission profile that denies the whole disk holds what is left; mahcode's
//! MCP server is the only one.

use std::path::Path;

use mahcode_core::SessionId;
use toml::{Table, Value};

use super::engine_home::{Home, SERVER, clear, share_login, write_private};
use super::permissions::Permission;
use super::policy::Policy;

const PROFILE: &str = "locked";
/// What survives in `CODEX_HOME` from one launch to the next.
const KEPT: [&str; 3] = ["sessions", "installation_id", "models_cache.json"];
/// The user's settings that choose the model and the account.
const CARRIED: [&str; 9] = [
    "model",
    "model_provider",
    "model_providers",
    "model_reasoning_effort",
    "model_reasoning_summary",
    "forced_login_method",
    "cli_auth_credentials_store",
    "chatgpt_base_url",
    "openai_base_url",
];
/// Features that give the model tools or run code, all switched off.
const OFF: [&str; 16] = [
    "shell_tool",
    "unified_exec",
    "view_image",
    "hooks",
    "plugins",
    "remote_plugin",
    "apps",
    "goals",
    "image_generation",
    "browser_use",
    "computer_use",
    "skill_mcp_dependency_install",
    "sleep_tool",
    "in_app_browser",
    "in_app_local_automation",
    "workspace_dependencies",
];

/// Write `CODEX_HOME` afresh. `server` is the daemon's `/api/mcp` URL and the
/// token of this turn; `user_codex` is the user's own `CODEX_HOME`.
pub(crate) fn write(
    home: &Home,
    user_codex: &Path,
    policy: &Policy,
    session_id: SessionId,
    server: Option<(&str, &str)>,
) -> std::io::Result<()> {
    home.reset_workspace()?;
    let dir = home.codex();
    clear(&dir, |name| KEPT.contains(&name))?;
    share_login(&user_codex.join("auth.json"), &dir.join("auth.json"))?;
    let user = std::fs::read_to_string(user_codex.join("config.toml")).unwrap_or_default();
    write_private(&dir.join("config.toml"), &config(&user, policy, session_id, server))
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn table<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Table(entries.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

/// `config.toml` of a locked launch, keeping from `user` only [`CARRIED`].
pub(crate) fn config(
    user: &str,
    policy: &Policy,
    session_id: SessionId,
    server: Option<(&str, &str)>,
) -> String {
    let mut config: Table = user.parse().unwrap_or_default();
    config.retain(|key, _| CARRIED.contains(&key));
    let web = if policy.allows(Permission::Web) { "live" } else { "disabled" };
    let features: Table = OFF.iter().map(|name| (name.to_string(), Value::Boolean(false))).collect();
    let off = Value::Boolean(false);
    for (key, value) in [
        ("approval_policy", text("never")),
        // Not `sandbox_mode`, which would override the profile.
        ("default_permissions", text(PROFILE)),
        ("web_search", text(web)),
        ("project_doc_max_bytes", Value::Integer(0)),
        ("features", Value::Table(features)),
        ("agents", table([("enabled", off.clone())])),
        (
            "skills",
            table([("include_instructions", off.clone()), ("bundled", table([("enabled", off)]))]),
        ),
        (
            "permissions",
            table([(PROFILE, table([("filesystem", table([(":root", text("deny"))]))]))]),
        ),
    ] {
        config.insert(key.into(), value);
    }
    if let Some((url, token)) = server {
        let headers = table([
            ("Authorization", text(format!("Bearer {token}"))),
            (crate::external_permissions::MCP_SESSION_HEADER, text(session_id.to_string())),
        ]);
        let own = table([
            ("url", text(url)),
            ("http_headers", headers),
            ("default_tools_approval_mode", text("approve")),
            ("required", Value::Boolean(true)),
            // A command runs as long as the API loop would let it.
            ("tool_timeout_sec", Value::Integer(7500)),
        ]);
        config.insert("mcp_servers".into(), table([(SERVER, own)]));
    }
    config.to_string()
}

/// The flags of a locked launch. Everything else is in `config.toml`; a key this
/// version does not know stops it rather than being skipped.
pub(crate) fn args() -> Vec<String> {
    vec!["--strict-config".into(), "--ignore-rules".into()]
}
