use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone)]
pub(super) enum ServerTransport {
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        cwd: Option<PathBuf>,
    },
    Http {
        url: String,
        headers: BTreeMap<String, String>,
    },
    Unsupported(String),
}

#[derive(Clone)]
pub(super) struct McpServerConfig {
    #[allow(dead_code)]
    pub family: String,
    pub name: String,
    pub source: String,
    pub project_local: bool,
    pub enabled: bool,
    pub transport: ServerTransport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerStatus {
    pub name: String,
    pub source: String,
    pub status: String,
}

pub(super) fn discover_configs(workspace: &Path) -> (Vec<McpServerConfig>, Vec<McpServerStatus>) {
    #[cfg(test)]
    {
        let _ = workspace;
        (
            Vec::new(),
            vec![McpServerStatus {
                name: "<discovery>".into(),
                source: "test build".into(),
                status: "external MCP discovery is disabled in test builds".into(),
            }],
        )
    }
    #[cfg(not(test))]
    super::self_ref::without_self(discover_configs_from_sources(workspace))
}

/// Whether the canonical workspace root has an explicit per-user trust entry.
/// Untrusted project declarations must never launch processes or contact their
/// configured endpoints.
pub(super) fn project_is_trusted(workspace: &Path) -> bool {
    let Some(path) = trust_registry_path() else {
        return false;
    };
    project_is_trusted_at(workspace, &path)
}

fn project_is_trusted_at(workspace: &Path, registry: &Path) -> bool {
    let Ok(project) = std::fs::canonicalize(workspace) else {
        return false;
    };
    let Ok(contents) = std::fs::read_to_string(registry) else {
        return false;
    };
    serde_json::from_str::<Vec<String>>(&contents).is_ok_and(|projects| {
        projects
            .iter()
            .any(|entry| entry == &project.to_string_lossy())
    })
}

/// Add or remove a project root from the user's MCP trust registry.
pub fn set_project_trusted(workspace: &Path, trusted: bool) -> Result<(), String> {
    let path = trust_registry_path().ok_or_else(|| "home directory is unavailable".to_string())?;
    set_project_trusted_at(workspace, trusted, &path)
}

fn set_project_trusted_at(workspace: &Path, trusted: bool, path: &Path) -> Result<(), String> {
    let project = std::fs::canonicalize(workspace)
        .map_err(|error| format!("cannot resolve project path: {error}"))?
        .to_string_lossy()
        .to_string();
    let mut projects = match std::fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str::<Vec<String>>(&contents)
            .map_err(|error| format!("invalid MCP trust registry: {error}"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("cannot read MCP trust registry: {error}")),
    };
    projects.retain(|entry| entry != &project);
    if trusted {
        projects.push(project);
        projects.sort();
    }
    let parent = path
        .parent()
        .ok_or_else(|| "MCP trust registry has no parent directory".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create MCP config directory: {error}"))?;
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let contents = serde_json::to_vec_pretty(&projects)
        .map_err(|error| format!("cannot encode MCP trust registry: {error}"))?;
    write_private_file(&temp, &contents)
        .map_err(|error| format!("cannot write MCP trust registry: {error}"))?;
    std::fs::rename(&temp, path)
        .map_err(|error| format!("cannot update MCP trust registry: {error}"))
}

fn trust_registry_path() -> Option<PathBuf> {
    trust_registry_path_from_env(
        std::env::var_os("MAHCODE_DATA_DIR").as_deref(),
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

pub(super) fn trust_registry_path_from_env(
    data_dir: Option<&std::ffi::OsStr>,
    xdg_config_home: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if let Some(dir) = data_dir.filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join("trusted-mcp-projects.json"));
    }
    let config_dir = xdg_config_home
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            home.filter(|h| !h.is_empty())
                .map(|h| PathBuf::from(h).join(".config"))
        })?;
    Some(config_dir.join("mahcode/trusted-mcp-projects.json"))
}

#[cfg(unix)]
fn write_private_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    std::io::Write::write_all(&mut file, contents)
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, contents)
}

fn read_project_config(
    trusted: bool,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
    read: impl FnOnce(
        &mut Vec<McpServerConfig>,
        &mut Vec<McpServerStatus>,
        &mut std::collections::HashSet<String>,
    ),
) {
    if trusted {
        read(configs, statuses, seen);
        return;
    }
    let mut project_configs = Vec::new();
    let mut project_statuses = Vec::new();
    read(
        &mut project_configs,
        &mut project_statuses,
        &mut std::collections::HashSet::new(),
    );
    statuses.extend(
        project_configs.into_iter().map(|config| McpServerStatus {
            name: config.name,
            source: config.source,
            status:
                "blocked until this project is trusted; run `mahcode mcp trust` from the project"
                    .into(),
        }),
    );
    statuses.extend(project_statuses);
}

#[cfg(test)]
#[path = "config_trust_tests.rs"]
mod config_trust_tests;

#[cfg(not(test))]
pub(super) fn discover_configs_from_sources(workspace: &Path) -> (Vec<McpServerConfig>, Vec<McpServerStatus>) {
    let home = home_dir();
    let mut configs = Vec::new();
    let mut statuses = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let project_trusted = project_is_trusted(workspace);

    // mahcode native project MCP config in .mc/mcp.json or .mc/mcp.jsonc
    let mc_project_json = workspace.join(".mc/mcp.json");
    let mc_project_jsonc = workspace.join(".mc/mcp.jsonc");
    for path in [mc_project_json, mc_project_jsonc] {
        read_project_config(
            project_trusted,
            &mut configs,
            &mut statuses,
            &mut seen,
            |c, s, h| {
                read_json_source(&path, "mahcode project", None, &[], c, s, h);
            },
        );
    }

    let mut codex_files = vec![(workspace.join(".codex/config.toml"), "codex project")];
    let codex_home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|p| p.join(".codex")));
    if let Some(dir) = codex_home {
        codex_files.push((dir.join("config.toml"), "codex global"));
    }
    for (path, source) in codex_files {
        if source == "codex project" {
            read_project_config(
                project_trusted,
                &mut configs,
                &mut statuses,
                &mut seen,
                |c, s, h| {
                    read_toml_source(&path, source, c, s, h);
                },
            );
        } else {
            read_toml_source(&path, source, &mut configs, &mut statuses, &mut seen);
        }
    }

    // OpenCode's explicit file override wins over its config-directory file;
    // project files then win over all global files.
    let mut opencode_files = vec![
        (
            workspace.join("opencode.json"),
            "opencode project".to_string(),
        ),
        (
            workspace.join("opencode.jsonc"),
            "opencode project".to_string(),
        ),
        (
            workspace.join(".opencode/opencode.json"),
            "opencode project".to_string(),
        ),
        (
            workspace.join(".opencode/opencode.jsonc"),
            "opencode project".to_string(),
        ),
    ];
    if let Some(path) = std::env::var_os("OPENCODE_CONFIG") {
        opencode_files.push((PathBuf::from(path), "opencode override".to_string()));
    }
    if let Some(path) = std::env::var_os("OPENCODE_CONFIG_DIR") {
        let dir = PathBuf::from(path);
        opencode_files.push((dir.join("opencode.json"), "opencode global".to_string()));
        opencode_files.push((dir.join("opencode.jsonc"), "opencode global".to_string()));
    } else if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        let dir = PathBuf::from(path).join("opencode");
        opencode_files.push((dir.join("opencode.json"), "opencode global".to_string()));
        opencode_files.push((dir.join("opencode.jsonc"), "opencode global".to_string()));
    } else if let Some(home) = &home {
        opencode_files.push((
            home.join(".config/opencode/opencode.json"),
            "opencode global".to_string(),
        ));
        opencode_files.push((
            home.join(".config/opencode/opencode.jsonc"),
            "opencode global".to_string(),
        ));
        opencode_files.push((
            home.join(".opencode/opencode.json"),
            "opencode global".to_string(),
        ));
        opencode_files.push((
            home.join(".opencode/opencode.jsonc"),
            "opencode global".to_string(),
        ));
    }
    for (path, source) in opencode_files {
        if source == "opencode project" {
            read_project_config(
                project_trusted,
                &mut configs,
                &mut statuses,
                &mut seen,
                |c, s, h| {
                    read_jsonc_source(&path, &source, c, s, h);
                },
            );
        } else {
            read_jsonc_source(&path, &source, &mut configs, &mut statuses, &mut seen);
        }
    }

    // Claude project declarations are considered before the user's global
    // file. A project's enabled/disabled lists control .mcp.json entries.
    let claude_project = workspace.join(".mcp.json");
    let claude_user = home.as_ref().map(|p| p.join(".claude.json"));
    let mut disabled_project_json = Vec::new();
    let mut enabled_project = Vec::new();
    let mut disabled_servers = Vec::new();
    if let Some(user_path) = &claude_user {
        if let Ok(contents) = std::fs::read_to_string(user_path) {
            if let Ok(value) = serde_json::from_str::<Value>(&contents) {
                if let Some(project) =
                    value
                        .get("projects")
                        .and_then(Value::as_object)
                        .and_then(|projects| {
                            projects.get(
                                &std::fs::canonicalize(workspace)
                                    .unwrap_or_else(|_| workspace.to_path_buf())
                                    .to_string_lossy()
                                    .to_string(),
                            )
                        })
                {
                    disabled_project_json = string_array(project.get("disabledMcpjsonServers"));
                    enabled_project = string_array(project.get("enabledMcpjsonServers"));
                    disabled_servers = string_array(project.get("disabledMcpServers"));
                }
            }
        }
    }
    if let Some(user_path) = &claude_user {
        read_claude_project_servers(user_path, workspace, &mut configs, &mut statuses, &mut seen);
    }
    read_project_config(
        project_trusted,
        &mut configs,
        &mut statuses,
        &mut seen,
        |c, s, h| {
            read_json_source(
                &claude_project,
                "claude project",
                Some((&enabled_project, &disabled_project_json)),
                &disabled_servers,
                c,
                s,
                h,
            );
        },
    );
    if let Some(path) = claude_user {
        read_json_source(
            &path,
            "claude user",
            None,
            &disabled_servers,
            &mut configs,
            &mut statuses,
            &mut seen,
        );
    }
    (configs, statuses)
}

#[cfg(not(test))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn read_toml_source(
    path: &Path,
    source: &str,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return;
    };
    match toml::from_str::<toml::Value>(&contents) {
        Ok(value) => {
            if let Some(raw_servers) = value.get("mcp_servers") {
                let Some(servers) = raw_servers.as_table() else {
                    statuses.push(McpServerStatus {
                        name: "<config>".into(),
                        source: source.into(),
                        status: "mcp_servers must be a table".into(),
                    });
                    return;
                };
                for (name, raw) in servers {
                    let value = serde_json::to_value(raw).unwrap_or(Value::Null);
                    insert_server(name, &value, source, path, configs, statuses, seen);
                }
            }
        }
        Err(_) => statuses.push(McpServerStatus {
            name: "<config>".into(),
            source: source.into(),
            status: "invalid TOML configuration".into(),
        }),
    }
}

fn read_jsonc_source(
    path: &Path,
    source: &str,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return;
    };
    match strip_jsonc(&contents).and_then(|clean| serde_json::from_str::<Value>(&clean).ok()) {
        Some(value) => {
            if value.get("mcp").is_some_and(|raw| !raw.is_object()) {
                statuses.push(McpServerStatus {
                    name: "<config>".into(),
                    source: source.into(),
                    status: "mcp server map must be an object".into(),
                });
            } else {
                read_server_map(&value, "mcp", source, path, configs, statuses, seen);
            }
        }
        None => statuses.push(McpServerStatus {
            name: "<config>".into(),
            source: source.into(),
            status: "invalid JSONC configuration".into(),
        }),
    }
}

fn read_json_source(
    path: &Path,
    source: &str,
    project_flags: Option<(&[String], &[String])>,
    disabled_servers: &[String],
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return;
    };
    let parsed = serde_json::from_str::<Value>(&contents).ok()
        .or_else(|| strip_jsonc(&contents).and_then(|clean| serde_json::from_str::<Value>(&clean).ok()));
    match parsed {
        Some(value) => {
            if value.get("mcpServers").is_some_and(|raw| !raw.is_object()) {
                statuses.push(McpServerStatus {
                    name: "<config>".into(),
                    source: source.into(),
                    status: "mcpServers must be an object".into(),
                });
            }
            if let Some(servers) = value.get("mcpServers").and_then(Value::as_object) {
                for (name, raw) in servers {
                    let disabled = disabled_servers.contains(name)
                        || value
                            .get("disabledMcpServers")
                            .is_some_and(|v| string_array(Some(v)).contains(name));
                    let enabled_by_flag =
                        project_flags.is_some_and(|(enabled, _)| enabled.contains(name));
                    let disabled_by_flag =
                        project_flags.is_some_and(|(_, disabled)| disabled.contains(name));
                    let mut raw = raw.clone();
                    if disabled
                        || disabled_by_flag
                        || (project_flags.is_some_and(|(enabled, _)| !enabled.is_empty())
                            && !enabled_by_flag)
                    {
                        if let Some(object) = raw.as_object_mut() {
                            object.insert("disabled".into(), Value::Bool(true));
                        }
                    }
                    insert_server(name, &raw, source, path, configs, statuses, seen);
                }
            }
        }
        None => statuses.push(McpServerStatus {
            name: "<config>".into(),
            source: source.into(),
            status: "invalid JSON configuration".into(),
        }),
    }
}

fn read_claude_project_servers(
    user_path: &Path,
    workspace: &Path,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Ok(contents) = std::fs::read_to_string(user_path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&contents) else {
        return;
    };
    let key = std::fs::canonicalize(workspace)
        .unwrap_or_else(|_| workspace.to_path_buf())
        .to_string_lossy()
        .to_string();
    if let Some(project) = value
        .get("projects")
        .and_then(Value::as_object)
        .and_then(|projects| projects.get(&key))
    {
        read_server_map(
            project,
            "mcpServers",
            "claude project override",
            user_path,
            configs,
            statuses,
            seen,
        );
    }
}

fn read_server_map(
    root: &Value,
    key: &str,
    source: &str,
    path: &Path,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Some(raw_servers) = root.get(key) else {
        return;
    };
    let Some(servers) = raw_servers.as_object() else {
        statuses.push(McpServerStatus {
            name: "<config>".into(),
            source: source.into(),
            status: format!("{key} must be an object"),
        });
        return;
    };
    for (name, raw) in servers {
        insert_server(name, raw, source, path, configs, statuses, seen);
    }
}

fn insert_server(
    name: &str,
    raw: &Value,
    source: &str,
    config_path: &Path,
    configs: &mut Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    seen: &mut std::collections::HashSet<String>,
) {
    // Source order is precedence order. First declaration wins and shadowed
    // entries remain visible as status records without exposing config data.
    let family = source
        .split_whitespace()
        .next()
        .unwrap_or("unknown")
        .to_ascii_lowercase();
    let identity = name.to_string();
    if !seen.insert(identity) {
        statuses.push(McpServerStatus {
            name: name.into(),
            source: source.into(),
            status: "shadowed by higher-precedence server".into(),
        });
        return;
    }
    let enabled = !raw
        .get("disabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && raw.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    let transport = parse_transport(raw, source, config_path);
    configs.push(McpServerConfig {
        family,
        name: name.into(),
        source: source.into(),
        project_local: matches!(
            source,
            "mahcode project" | "codex project" | "opencode project" | "claude project"
        ),
        enabled,
        transport,
    });
}

fn parse_transport(raw: &Value, source: &str, config_path: &Path) -> ServerTransport {
    if let Some(command_value) = raw.get("command") {
        let (command, command_args) = match command_value {
            Value::Array(array) => {
                let Some(command) = array.first().and_then(Value::as_str) else {
                    return ServerTransport::Unsupported("missing command".into());
                };
                (
                    command.to_owned(),
                    array
                        .iter()
                        .skip(1)
                        .filter_map(Value::as_str)
                        .map(|v| expand_env(v, source))
                        .collect::<Vec<_>>(),
                )
            }
            Value::String(command) => (expand_env(command, source), Vec::new()),
            _ => return ServerTransport::Unsupported("invalid command value".into()),
        };
        let mut args = command_args;
        args.extend(
            raw.get("args")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|v| expand_env(v, source)),
        );
        let env = env_map(raw, source);
        let cwd = raw
            .get("cwd")
            .and_then(Value::as_str)
            .map(|v| expand_env(v, source));
        if has_unresolved_env(&command)
            || args.iter().any(|v| has_unresolved_env(v))
            || env.values().any(|v| has_unresolved_env(v))
            || cwd.as_deref().is_some_and(has_unresolved_env)
        {
            return ServerTransport::Unsupported(
                "required command environment reference is unset".into(),
            );
        }
        return ServerTransport::Stdio {
            command,
            args,
            env,
            cwd: cwd.map(|v| resolve_path(&v, config_path)),
        };
    }
    let kind = raw.get("type").and_then(Value::as_str).unwrap_or("");
    let url = raw.get("url").and_then(Value::as_str);
    if kind == "sse" || raw.get("transport").and_then(Value::as_str) == Some("sse") {
        return ServerTransport::Unsupported("legacy SSE transport is not supported".into());
    }
    if kind == "http" || kind == "remote" || url.is_some() {
        if raw.get("oauth").is_some() || raw.get("auth").is_some_and(|v| v != &Value::Null) {
            return ServerTransport::Unsupported("OAuth/configured interactive auth is not supported; use an environment-backed bearer token".into());
        }
        let Some(url) = url else {
            return ServerTransport::Unsupported("missing remote MCP URL".into());
        };
        let mut headers = string_map(
            raw.get("http_headers").or_else(|| raw.get("headers")),
            source,
        );
        headers.extend(string_map(raw.get("headers"), source));
        if let Some(name) = raw.get("bearer_token_env_var").and_then(Value::as_str) {
            if let Some(token) = mahcode_core::secrets::get(name) {
                headers.insert("Authorization".into(), format!("Bearer {token}"));
            } else {
                return ServerTransport::Unsupported(
                    "bearer token environment variable is unset".into(),
                );
            }
        }
        if let Some(name) = raw.get("env_http_headers").and_then(Value::as_object) {
            for (header, value) in name {
                if let Some(env_name) = value.as_str() {
                    if let Some(token) = mahcode_core::secrets::get(env_name) {
                        headers.insert(header.clone(), token);
                    } else {
                        return ServerTransport::Unsupported(
                            "HTTP header environment variable is unset".into(),
                        );
                    }
                }
            }
        }
        for value in headers.values_mut() {
            *value = expand_env(value, source);
        }
        let expanded_url = expand_env(url, source);
        if headers.values().any(|v| has_unresolved_env(v)) || has_unresolved_env(&expanded_url) {
            return ServerTransport::Unsupported(
                "unresolved environment reference in HTTP headers".into(),
            );
        }
        return ServerTransport::Http {
            url: expanded_url,
            headers,
        };
    }
    ServerTransport::Unsupported("unsupported or incomplete MCP server configuration".into())
}

fn env_map(raw: &Value, source: &str) -> BTreeMap<String, String> {
    let mut env = string_map(raw.get("env").or_else(|| raw.get("environment")), source);
    if let Some(vars) = raw.get("env_vars").and_then(Value::as_array) {
        for name in vars.iter().filter_map(Value::as_str) {
            if let Some(value) = mahcode_core::secrets::get(name) {
                env.entry(name.into()).or_insert(value);
            }
        }
    }
    env
}

fn string_map(value: Option<&Value>, source: &str) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| value.as_str().map(|v| (key.clone(), expand_env(v, source))))
        .collect()
}

fn expand_env(value: &str, source: &str) -> String {
    let _ = source;
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find(['$', '{']) {
        output.push_str(&rest[..start]);
        let token = &rest[start..];
        let parsed = token
            .strip_prefix("${")
            .and_then(|v| v.find('}').map(|end| (&v[..end], end + 3)))
            .or_else(|| {
                token
                    .strip_prefix("{env:")
                    .and_then(|v| v.find('}').map(|end| (&v[..end], end + 6)))
            });
        let Some((name, length)) = parsed else {
            output.push_str(&token[..1]);
            rest = &token[1..];
            continue;
        };
        if let Some(resolved) = mahcode_core::secrets::get(name) {
            output.push_str(&resolved);
        } else {
            output.push_str(&token[..length]);
        }
        rest = &token[length..];
    }
    output.push_str(rest);
    output
}

fn has_unresolved_env(value: &str) -> bool {
    value.contains("${") || value.contains("{env:")
}

fn resolve_path(path: &str, config_path: &Path) -> PathBuf {
    let candidate = PathBuf::from(path);
    if candidate.is_absolute() {
        candidate
    } else {
        config_path
            .parent()
            .unwrap_or(Path::new("."))
            .join(candidate)
    }
}

fn string_array(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn strip_jsonc(source: &str) -> Option<String> {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for c in chars.by_ref() {
                if c == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut prev = ' ';
            let mut closed = false;
            for c in chars.by_ref() {
                if prev == '*' && c == '/' {
                    closed = true;
                    break;
                }
                prev = c;
            }
            if !closed {
                return None;
            }
        } else {
            out.push(ch);
        }
    }
    if in_string {
        return None;
    }
    // JSONC permits trailing commas. Remove them only outside strings.
    let mut clean = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    let mut string = false;
    let mut escape = false;
    while let Some(ch) = chars.next() {
        if string {
            clean.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                string = false;
            }
        } else if ch == '"' {
            string = true;
            clean.push(ch);
        } else if ch == ',' {
            let mut lookahead = chars.clone();
            while lookahead.peek().is_some_and(|c| c.is_whitespace()) {
                lookahead.next();
            }
            if !matches!(lookahead.peek(), Some('}' | ']')) {
                clean.push(ch);
            }
        } else {
            clean.push(ch);
        }
    }
    Some(clean)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
