//! Restrictions on the CLI engines, using their own flags, and what each
//! engine cannot enforce.

use std::collections::BTreeMap;
use std::path::Path;

use mahcode_core::SessionId;
use mahcode_core::env_scrub::CALLER_SESSION_ENV;
use serde_json::{Value, json};

use crate::bot_mcp_setup::McpLaunch;
use crate::dispatch_external::{ExternalEngineKind, detect_external_engine};

use super::engine_home::Home;
use super::permissions::{BotPermissions, Permission};
use crate::scoped_tokens::ScopedToken;
use super::policy::Policy;

/// Switches the engine behind `model` cannot fully enforce: key to a short
/// note. API models enforce all of them.
pub(crate) fn notes(model: Option<&str>) -> BTreeMap<&'static str, &'static str> {
    let entries: &[(Permission, &str)] =
        match detect_external_engine(model, "", None) {
            None | Some(ExternalEngineKind::ClaudeCode) => &[],
            Some(ExternalEngineKind::Antigravity) => &[
                (Permission::Web, "Antigravity cannot switch off its web search."),
                (Permission::Browser, "Antigravity may still offer some browser tools."),
            ],
            Some(ExternalEngineKind::Codex) => &[
                (Permission::Files, "Codex can still read files with commands."),
                (Permission::FilesElsewhere, "Codex can only block writing elsewhere, not reading."),
                (Permission::Commands, "Codex cannot switch commands off; they run in its sandbox."),
                (Permission::Mcp, "Codex still loads your MCP servers."),
            ],
        };
    entries.iter().map(|(p, note)| (p.key(), *note)).collect()
}

/// What the settings page says about a switch while the bot is locked. The
/// lock holds the same on every engine.
pub(crate) fn locked_notes() -> BTreeMap<&'static str, String> {
    let mut notes = BTreeMap::new();
    if let Some(why) = super::lock::sandbox::unavailable() {
        notes.insert(
            Permission::Commands.key(),
            format!("Commands are refused while locked: {why}."),
        );
    } else {
        notes.insert(
            Permission::Commands.key(),
            "While locked, commands see only its folders and the system, with no network.".into(),
        );
    }
    notes.insert(
        Permission::Browser.key(),
        "While locked: public web pages only, no page scripts, uploads only from its folder.".into(),
    );
    notes
}

/// The notes that matter now: those of switches that are off.
pub(crate) fn unenforced(
    model: Option<&str>,
    permissions: &BotPermissions,
) -> BTreeMap<&'static str, &'static str> {
    // The lock is enforced by every engine.
    if permissions.locked() {
        return BTreeMap::new();
    }
    let mut notes = notes(model);
    notes.retain(|key, _| {
        !super::permissions::ALL.iter().any(|p| p.key() == *key && permissions.allows(*p))
    });
    notes
}

/// What the launch needs from the host.
#[derive(Debug, Default, Clone)]
pub(crate) struct Host {
    /// Claude Code `--mcp-config` file.
    pub mcp_config: Option<std::path::PathBuf>,
    /// The user's own MCP server names for this engine, `local-mahcode` excluded.
    pub mcp_servers: Vec<String>,
    /// How to reach this daemon's MCP server (Codex).
    pub launch: Option<McpLaunch>,
}

/// The flags that replace the engine's permission-mode flags.
pub(crate) fn args(
    engine: ExternalEngineKind,
    policy: &Policy,
    session_id: SessionId,
    host: &Host,
) -> Vec<String> {
    match engine {
        ExternalEngineKind::ClaudeCode => claude_args(policy, host),
        ExternalEngineKind::Antigravity if policy.locked() => {
            super::agy::args(&Home::current(session_id))
        }
        ExternalEngineKind::Antigravity => agy_args(policy, host),
        ExternalEngineKind::Codex if policy.locked() => super::codex::args(),
        ExternalEngineKind::Codex => codex_args(policy, session_id, host),
    }
}

/// Claude Code for a locked bot: none of its own tools that touch this
/// computer. Files, commands, pages and the browser come from mahcode
/// ([`super::lock::mcp`]); its web search runs at Anthropic.
fn locked_claude_args(policy: &Policy, host: &Host) -> Vec<String> {
    let mut tools = vec!["TodoWrite"];
    let mut allowed = vec!["mcp__local-mahcode"];
    if policy.allows(Permission::Web) {
        tools.push("WebSearch");
        allowed.push("WebSearch");
    }
    let mut args: Vec<String> = [
        "--restricted",
        "--tools",
        &tools.join(","),
        "--allowedTools",
        &allowed.join(","),
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-chrome",
        "--permission-mode",
        "default",
        "--system-prompt-snapshot",
        "off",
    ]
    .map(String::from)
    .to_vec();
    if let Some(path) = &host.mcp_config {
        args.push("--mcp-config".into());
        args.push(path.display().to_string());
    }
    args
}

/// What a locked Claude Code must not do on its own: expand `@path` in a
/// message, load `CLAUDE.md` (which can import any file), or run git in a
/// folder whose repository settings the bot can write.
pub(crate) const LOCKED_CLAUDE_ENV: [(&str, &str); 6] = [
    ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
    ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1"),
    ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
    ("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1"),
    ("GIT_DIR", "/dev/null"),
    // A command runs as long as the API loop would let it.
    ("MCP_TOOL_TIMEOUT", "7500000"),
];

fn claude_args(policy: &Policy, host: &Host) -> Vec<String> {
    if policy.locked() {
        return locked_claude_args(policy, host);
    }
    let on = |p| policy.allows(p);
    let mut tools = vec!["TodoWrite"];
    let mut allowed: Vec<String> = Vec::new();
    if on(Permission::Files) {
        tools.extend(["Read", "Glob", "Grep", "Edit", "Write", "NotebookEdit"]);
        // Inside the folder, `acceptEdits` needs no rule; a rule would widen it.
        if on(Permission::FilesElsewhere) {
            allowed.extend(["Read", "Glob", "Grep", "Edit", "Write", "NotebookEdit"].map(String::from));
            tools.push("Skill");
            allowed.push("Skill".into());
        }
    }
    if on(Permission::Commands) {
        tools.extend(["Bash", "TaskOutput", "TaskStop"]);
        allowed.extend(["Bash", "TaskOutput", "TaskStop"].map(String::from));
    }
    if on(Permission::Web) {
        tools.extend(["WebSearch", "WebFetch"]);
        allowed.extend(["WebSearch", "WebFetch"].map(String::from));
    }
    allowed.push("mcp__local-mahcode".into());
    if on(Permission::Mcp) {
        allowed.extend(host.mcp_servers.iter().map(|name| format!("mcp__{name}")));
    }
    if on(Permission::Browser) {
        allowed.push("mcp__claude-in-chrome".into());
    }
    let mut args: Vec<String> = [
        "--tools",
        &tools.join(","),
        "--allowedTools",
        &allowed.join(","),
        // No user or folder settings: no hooks, rules, memories or servers.
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--permission-mode",
        if on(Permission::Files) { "acceptEdits" } else { "default" },
        // Changed switches must reach a resumed conversation's prompt.
        "--system-prompt-snapshot",
        "off",
    ]
    .map(String::from)
    .to_vec();
    if !on(Permission::FilesElsewhere) {
        args.push("--disable-slash-commands".into());
    }
    args.push(if on(Permission::Browser) { "--chrome" } else { "--no-chrome" }.into());
    if let Some(path) = &host.mcp_config {
        args.push("--mcp-config".into());
        args.push(path.display().to_string());
    }
    args
}

/// Unlocked `agy` without `--dangerously-skip-permissions`: in print mode whatever
/// would prompt is refused, and deny rules hold in every mode.
fn agy_args(policy: &Policy, host: &Host) -> Vec<String> {
    let on = |p| policy.allows(p);
    let folder = policy.folder.to_string_lossy();
    let mut allow = vec!["mcp(local-mahcode/*)".to_string()];
    let mut deny = Vec::new();
    let files: &[String] = &if on(Permission::FilesElsewhere) {
        vec!["read_file(*)".into(), "write_file(*)".into()]
    } else {
        vec![format!("read_file({folder})"), format!("write_file({folder})")]
    };
    if on(Permission::Files) {
        allow.extend_from_slice(files);
    } else {
        deny.extend(["read_file(*)".to_string(), "write_file(*)".to_string()]);
    }
    for (permission, rule) in [
        (Permission::Commands, "command(*)"),
        (Permission::Web, "read_url(*)"),
        (Permission::Browser, "execute_url(*)"),
    ] {
        if on(permission) { &mut allow } else { &mut deny }.push(rule.to_string());
    }
    if on(Permission::Mcp) {
        allow.push("mcp(*)".into());
    } else {
        deny.extend(host.mcp_servers.iter().map(|name| format!("mcp({name}/*)")));
    }
    let settings = json!({
        "toolPermission": "request-review",
        "agentMode": "",
        "allowNonWorkspaceAccess": on(Permission::FilesElsewhere),
        "trustedWorkspaces": [folder],
        "permissions": { "allow": allow, "deny": deny },
    });
    // A shared server would not know which session calls mahcode.
    vec!["--no-server".into(), "--settings".into(), settings.to_string()]
}

/// A TOML basic string (JSON escaping is compatible).
fn toml_string(value: &str) -> String {
    Value::from(value).to_string()
}

fn codex_args(policy: &Policy, session_id: SessionId, host: &Host) -> Vec<String> {
    let on = |p| policy.allows(p);
    let sandbox = if on(Permission::FilesElsewhere) {
        "danger-full-access"
    } else if on(Permission::Files) {
        "workspace-write"
    } else {
        "read-only"
    };
    let web = if on(Permission::Web) { "live" } else { "disabled" };
    let mut overrides = vec![
        "approval_policy=\"never\"".to_string(),
        format!("sandbox_mode={}", toml_string(sandbox)),
        format!("web_search={}", toml_string(web)),
    ];
    // Codex gives MCP servers a filtered environment, so the caller is named
    // in the server's own settings for the daemon to recognise it.
    if let Some(launch) = &host.launch {
        let mut serve = vec!["mcp".to_string(), "serve".to_string()];
        if let Some(port) = launch.port {
            serve.extend(["--port".to_string(), port.to_string()]);
        }
        let list: Vec<String> = serve.iter().map(|a| toml_string(a)).collect();
        let mut env = format!("{CALLER_SESSION_ENV}={}", toml_string(&session_id.to_string()));
        if let Some(dir) = &launch.data_dir {
            env.push_str(&format!(",MAHCODE_DATA_DIR={}", toml_string(dir)));
        }
        overrides.extend([
            format!("mcp_servers.local-mahcode.command={}", toml_string(&launch.bin)),
            format!("mcp_servers.local-mahcode.args=[{}]", list.join(",")),
            format!("mcp_servers.local-mahcode.env={{{env}}}"),
        ]);
    }
    overrides.into_iter().flat_map(|value| ["-c".to_string(), value]).collect()
}

/// One restricted launch: its flags and what they point at.
pub(crate) struct Launch {
    pub args: Vec<String>,
    pub env: Vec<(&'static str, std::ffi::OsString)>,
    /// Where to run instead of the folder.
    pub cwd: Option<std::path::PathBuf>,
    /// What a new conversation is told about its tools.
    pub note: Option<String>,
    _mcp_config: Option<crate::external_permissions::McpConfigFile>,
    /// Revoked when the turn ends.
    _token: Option<ScopedToken>,
}

/// The daemon's MCP URL and a token for `session_id` limited to the tools the
/// policy offers it, with those tools' names. `None` without a known port.
fn mcp_grant(
    state: &crate::AppState,
    policy: &Policy,
    session_id: SessionId,
) -> Option<(String, ScopedToken, Vec<String>)> {
    let port = crate::mcp_client::listen_port()?;
    let locked_tools: Vec<String> = super::lock::mcp::schemas(state, Some(session_id))
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(String::from))
        .collect();
    let allowed: Vec<String> = crate::mcp_bot_tools::tools_catalog()
        .iter()
        .chain(crate::mcp_tools::tools_catalog().iter())
        .chain(crate::mcp_automation_tools::tools_catalog().iter())
        .chain(crate::browser_pin::tools_catalog().iter())
        .chain(crate::session_ttl::tools_catalog().iter())
        .chain(crate::telegram::tool::tools_catalog().iter())
        .filter_map(|tool| tool["name"].as_str())
        .chain(["memory_search", "memory_remember"])
        .chain(crate::personal::messages::tool::offered(state, session_id))
        .chain(crate::personal::skills::tool::offered(state, session_id))
        .filter(|name| super::guard::offers(policy, name))
        .map(str::to_string)
        .chain(locked_tools)
        .collect();
    let names: Vec<&str> = allowed.iter().map(String::as_str).collect();
    let token = crate::scoped_tokens::issue(
        session_id,
        &names,
        crate::scoped_tokens::DEFAULT_SCOPED_TOKEN_TTL,
    );
    Some((format!("http://127.0.0.1:{port}/api/mcp"), token, allowed))
}

/// The entries `tools/list` gives a token allowed `names`.
fn listed(state: &crate::AppState, session_id: SessionId, names: &[String]) -> Vec<Value> {
    let mut tools = crate::bot_catalog::tools_list_for(state, Some(session_id))["tools"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    tools.extend(super::lock::mcp::schemas(state, Some(session_id)));
    tools.retain(|tool| tool["name"].as_str().is_some_and(|n| names.iter().any(|a| a == n)));
    tools
}

/// Write what a restricted launch needs and build its flags. An error means the
/// engine must not be started.
pub(crate) fn prepare(
    state: &crate::AppState,
    policy: &Policy,
    engine: ExternalEngineKind,
    session_id: SessionId,
) -> std::io::Result<Launch> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let mcp_on = policy.allows(Permission::Mcp);
    let mut host = Host { launch: Some(McpLaunch::current()), ..Host::default() };
    let (mut config, mut token, mut env, mut cwd, mut note) = (None, None, Vec::new(), None, None);
    match engine {
        ExternalEngineKind::ClaudeCode => {
            let servers = if mcp_on { claude_user_servers(&home) } else { Default::default() };
            host.mcp_servers = servers.keys().cloned().collect();
            // Without a known port the bot gets no mahcode tools.
            let mcp = mcp_grant(state, policy, session_id).map(|(url, token, _)| (url, token));
            match crate::external_permissions::McpConfigFile::write_restricted(session_id, servers, mcp)
            {
                Ok(file) => {
                    host.mcp_config = Some(file.path().to_path_buf());
                    config = Some(file);
                }
                Err(error) => {
                    tracing::warn!(%session_id, %error, "failed to write restricted mcp-config");
                }
            }
        }
        ExternalEngineKind::Antigravity | ExternalEngineKind::Codex if policy.locked() => {
            let private = Home::current(session_id);
            let grant = mcp_grant(state, policy, session_id);
            let server = grant.as_ref().map(|(url, token, _)| (url.as_str(), token.as_str()));
            if engine == ExternalEngineKind::Antigravity {
                super::agy::write(&private, &home.join(".gemini"), policy, session_id, server)?;
            } else {
                let user = crate::codex_discovery::codex_home().unwrap_or_default();
                super::codex::write(&private, &user, policy, session_id, server)?;
                env.push(("CODEX_HOME", private.codex().into_os_string()));
            }
            cwd = Some(private.workspace());
            if let Some((_, grant, names)) = grant {
                let tools = listed(state, session_id, &names);
                let web = policy.allows(Permission::Web);
                note = super::engine_home::tool_note(engine, &tools, web);
                token = Some(grant);
            }
        }
        ExternalEngineKind::Antigravity => host.mcp_servers = agy_user_servers(&home),
        ExternalEngineKind::Codex => {}
    }
    Ok(Launch {
        args: args(engine, policy, session_id, &host),
        env,
        cwd,
        note,
        _mcp_config: config,
        _token: token,
    })
}

/// Claude Code's user-scope MCP servers, without ones that are mahcode itself.
pub(crate) fn claude_user_servers(home: &Path) -> serde_json::Map<String, Value> {
    let read = std::fs::read(home.join(".claude.json")).ok();
    let mut servers = read
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .and_then(|mut config| config.get_mut("mcpServers").map(Value::take))
        .and_then(|servers| match servers {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    servers.retain(|name, _| name != "local-mahcode" && name != "mahcode");
    servers
}

/// Antigravity's configured MCP server names, without mahcode's own.
pub(crate) fn agy_user_servers(home: &Path) -> Vec<String> {
    std::fs::read(home.join(".gemini/config/mcp_config.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .and_then(|config| {
            let servers = config.get("mcpServers")?.as_object()?;
            Some(servers.keys().filter(|n| *n != "local-mahcode").cloned().collect())
        })
        .unwrap_or_default()
}
