//! Agent profile parsing and prioritized profile discovery.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::{trace, warn};

use crate::discovery::agent_directories;
use crate::error::AgentError;

/// A specialized agent profile loaded from a markdown file with YAML
/// frontmatter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentProfile {
    /// Agent name, used as the lookup key in [`AgentRegistry`].
    pub name: String,
    /// Human-readable description of the agent.
    pub description: String,
    /// Preferred model, when the profile specifies one.
    pub model: Option<String>,
    /// Execution mode hint (`"foreground"` or `"background"`).
    pub mode: Option<String>,
    /// Tool names the agent is allowed to use, when restricted.
    pub tools: Option<Vec<String>>,
    /// Tool names explicitly denied by a Claude Code profile.
    #[serde(default)]
    pub disallowed_tools: Option<Vec<String>>,
    /// System prompt (the body of the markdown file).
    pub system_prompt: String,
}

impl AgentProfile {
    /// Parse an agent profile from markdown content with YAML frontmatter.
    ///
    /// Expected format:
    ///
    /// ```markdown
    /// ---
    /// name: rust-coder
    /// description: Writes idiomatic Rust code.
    /// model: claude-3-5-sonnet
    /// tools:
    ///   - read
    ///   - write
    /// ---
    /// You are an expert Rust engineer...
    /// ```
    ///
    /// The YAML block between the `---` fences supplies the profile fields;
    /// everything after the closing fence is the `system_prompt`. Optional
    /// fields (`model`, `mode`, `tools`) default to `None`.
    pub fn parse_markdown(content: &str) -> Result<Self, AgentError> {
        Self::parse_markdown_with_fallback_name(content, None)
    }

    /// Parse an agent profile from markdown content with YAML frontmatter,
    /// falling back to `fallback_name` (typically the file stem) when `name`
    /// is omitted from the frontmatter. If the content has no YAML frontmatter
    /// at all and `fallback_name` is supplied, the entire file is treated as
    /// the `system_prompt`.
    pub fn parse_markdown_with_fallback_name(
        content: &str,
        fallback_name: Option<&str>,
    ) -> Result<Self, AgentError> {
        let (frontmatter, body) = match split_frontmatter(content) {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(name) = fallback_name {
                    return Ok(Self {
                        name: name.to_string(),
                        description: String::new(),
                        model: None,
                        mode: None,
                        tools: None,
                        disallowed_tools: None,
                        system_prompt: content.trim().to_string(),
                    });
                }
                return Err(err);
            }
        };

        let fm: AgentProfileFrontmatter = serde_yaml::from_str(frontmatter).map_err(|e| {
            AgentError::Serialization(format!("invalid agent profile frontmatter: {e}"))
        })?;

        let name = fm
            .name
            .or_else(|| fallback_name.map(str::to_string))
            .ok_or_else(|| {
                AgentError::Serialization("agent profile frontmatter missing 'name'".to_string())
            })?;
        let description = fm.description.unwrap_or_default();
        let system_prompt = fm
            .system_prompt
            .unwrap_or_else(|| body.trim_start().to_string());

        Ok(Self {
            name,
            description,
            model: fm.model,
            mode: fm.mode,
            tools: fm.tools,
            disallowed_tools: fm.disallowed_tools,
            system_prompt,
        })
    }
}

/// Auxiliary frontmatter shape parsed from YAML. Only `name` is required;
/// everything else defaults.
#[derive(Debug, Deserialize)]
struct AgentProfileFrontmatter {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default, deserialize_with = "deserialize_tool_names")]
    tools: Option<Vec<String>>,
    #[serde(
        default,
        rename = "disallowedTools",
        deserialize_with = "deserialize_tool_names"
    )]
    disallowed_tools: Option<Vec<String>>,
    #[serde(default)]
    system_prompt: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ToolNames {
    List(Vec<String>),
    CommaSeparated(String),
}

fn deserialize_tool_names<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<ToolNames>::deserialize(deserializer).map(|names| {
        names.map(|names| {
            match names {
                ToolNames::List(names) => names,
                ToolNames::CommaSeparated(names) => names.split(',').map(str::to_string).collect(),
            }
            .into_iter()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect()
        })
    })
}

/// Split markdown content into `(frontmatter_yaml, body)`.
///
/// Returns an error when the content does not open with a `---` fence
/// (`\n` or `\r\n`) or the fence is never closed.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentError> {
    let rest = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
        .ok_or_else(|| {
            AgentError::Serialization("agent profile is missing YAML frontmatter".to_string())
        })?;

    // Search for a closing fence on its own line: `\n---` followed by `\n` or `\r\n`.
    let mut offset = 0;
    while let Some(rel) = rest[offset..].find("\n---") {
        let pos = offset + rel;
        let after = &rest[pos + 4..];
        if let Some(body) = after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
        {
            let frontmatter = rest[..pos].strip_suffix('\r').unwrap_or(&rest[..pos]);
            return Ok((frontmatter, body));
        }
        offset = pos + 4;
    }

    // Closing fence at the very end of the content: `\n---` (possibly with
    // a trailing newline).
    if let Some(pos) = rest.rfind("\n---") {
        let after = &rest[pos + 4..];
        if after.is_empty() || after == "\n" || after == "\r\n" {
            let frontmatter = rest[..pos].strip_suffix('\r').unwrap_or(&rest[..pos]);
            let body = after.trim_start_matches(['\r', '\n']);
            return Ok((frontmatter, body));
        }
    }

    Err(AgentError::Serialization(
        "agent profile frontmatter is not terminated by a closing `---` fence".to_string(),
    ))
}

// ---------------------------------------------------------------------------
// AgentRegistry
// ---------------------------------------------------------------------------

/// Registry of discovered [`AgentProfile`]s keyed by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRegistry {
    profiles: HashMap<String, RegisteredAgent>,
}

#[derive(Debug, Clone, PartialEq)]
struct RegisteredAgent {
    profile: AgentProfile,
    info: AgentInfo,
}

/// Searchable agent metadata. This deliberately excludes the profile prompt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentInfo {
    pub name: String,
    pub description: String,
    pub format: String,
    pub source_path: PathBuf,
    pub model: Option<String>,
    pub mode: Option<String>,
}

impl AgentRegistry {
    /// Discover agent profiles from the standard agent directories.
    ///
    /// Scans project `.mc`, `.mahcode`, and Codex locations before global
    /// Mahcode/Codex and OpenCode roots. Config-declared Codex `config_file`
    /// paths are resolved relative to their declaring config. The first valid
    /// definition for a name wins.
    pub fn discover(workspace_root: &Path, config_dir: Option<&Path>) -> Self {
        let codex_home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default()
                    .join(".codex")
            });
        Self::discover_with_codex_home(workspace_root, config_dir, &codex_home)
    }

    /// Discover profiles using an explicit Codex home. This also lets callers
    /// isolate discovery in tests without mutating process-wide environment.
    pub fn discover_with_codex_home(
        workspace_root: &Path,
        config_dir: Option<&Path>,
        codex_home: &Path,
    ) -> Self {
        let mut registry = Self::default();
        let directories = agent_directories(workspace_root, config_dir, codex_home);
        // Keep all project roots ahead of every user-level root. In particular,
        // project Claude/OpenCode profiles must not lose to global Mahcode ones.
        for dir in directories.iter().take(2) {
            discover_dir(dir, &mut registry);
        }
        if let Some(project_claude) = directories.get(2) {
            discover_claude_dir(project_claude, &mut registry);
        }
        let configs = codex_agent_configs(workspace_root, codex_home);
        if let Some(project_config) = configs.first() {
            discover_codex_config(project_config, &mut registry);
        }
        for dir in directories.iter().skip(3).take(3) {
            discover_dir(dir, &mut registry);
        }
        if let Some(global_mahcode) = directories.get(6) {
            discover_dir(global_mahcode, &mut registry);
        }
        if let Some(global_claude) = directories.get(7) {
            discover_claude_dir(global_claude, &mut registry);
        }
        if let Some(global_config) = configs.get(1) {
            discover_codex_config(global_config, &mut registry);
        }
        for dir in directories.iter().skip(8) {
            discover_dir(dir, &mut registry);
        }

        registry
    }

    /// Look up a profile by name.
    pub fn get(&self, name: &str) -> Option<&AgentProfile> {
        self.profiles.get(name).map(|entry| &entry.profile)
    }

    pub(crate) fn get_registered(&self, name: &str) -> Option<&AgentProfile> {
        self.profiles
            .get(name)
            .filter(|entry| entry.info.format == "registered")
            .map(|entry| &entry.profile)
    }

    /// Return searchable metadata, sorted by canonical name and excluding
    /// agent prompt bodies.
    pub fn list(&self) -> Vec<AgentInfo> {
        let mut agents: Vec<_> = self
            .profiles
            .values()
            .map(|entry| entry.info.clone())
            .collect();
        agents.sort_by(|left, right| left.name.cmp(&right.name));
        agents
    }

    /// Register a profile, keyed by its [`AgentProfile::name`].
    pub fn register(&mut self, profile: AgentProfile) {
        let name = profile.name.clone();
        trace!(agent = %name, "registered agent profile");
        self.profiles.insert(
            name.clone(),
            RegisteredAgent {
                info: AgentInfo {
                    name,
                    description: profile.description.clone(),
                    format: "registered".to_string(),
                    source_path: PathBuf::from("<registered>"),
                    model: profile.model.clone(),
                    mode: profile.mode.clone(),
                },
                profile,
            },
        );
    }

    /// Returns the number of registered profiles.
    pub fn len(&self) -> usize {
        self.profiles.len()
    }

    /// Returns `true` when no profiles are registered.
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

/// Read supported agent files in `dir` and register profiles not already
/// defined by a higher-priority root.
fn discover_dir(dir: &Path, registry: &mut AgentRegistry) {
    if !dir.is_dir() {
        return;
    }

    let mut entries: Vec<_> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.filter_map(|e| e.ok()).collect(),
        Err(e) => {
            warn!(dir = %dir.display(), error = %e, "failed to read agent directory");
            return;
        }
    };
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        discover_profile_file(&path, registry);
    }
}

/// Claude Code discovers nested agent markdown files. Walk those directories
/// without following symlinks so a profile tree cannot escape its configured
/// root or recurse through a symlink cycle.
fn discover_claude_dir(dir: &Path, registry: &mut AgentRegistry) {
    if !std::fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.file_type().is_dir()) {
        return;
    }
    let mut pending = vec![dir.to_path_buf()];
    let mut profile_files = Vec::new();
    while let Some(current) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file()
                && path.extension().and_then(|value| value.to_str()) == Some("md")
            {
                profile_files.push(path);
            }
        }
    }
    profile_files.sort();
    for path in profile_files {
        discover_profile_file_as(&path, "claude-md", registry);
    }
}

fn discover_profile_file_as(path: &Path, format: &str, registry: &mut AgentRegistry) {
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    let fallback = path.file_stem().and_then(|value| value.to_str());
    match AgentProfile::parse_markdown_with_fallback_name(&content, fallback) {
        Ok(profile) if !registry.profiles.contains_key(&profile.name) => {
            registry.insert_discovered(profile, path.to_path_buf(), format.to_string());
        }
        Ok(_) => {}
        Err(error) => {
            warn!(path = %path.display(), error = %error, "failed to parse Claude agent profile")
        }
    }
}

fn discover_profile_file(path: &Path, registry: &mut AgentRegistry) {
    discover_profile_file_with_fallback(path, None, None, registry);
}

fn discover_profile_file_with_fallback(
    path: &Path,
    fallback_name: Option<&str>,
    fallback_description: Option<&str>,
    registry: &mut AgentRegistry,
) {
    let extension = path.extension().and_then(|value| value.to_str());
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) => {
            warn!(path = %path.display(), error = %error, "failed to read agent profile");
            return;
        }
    };
    let stem = fallback_name.or_else(|| path.file_stem().and_then(|value| value.to_str()));
    let parsed = match extension {
        Some("md") => AgentProfile::parse_markdown_with_fallback_name(&content, stem),
        Some("toml") => parse_codex_agent(&content, stem),
        _ => return,
    };
    match parsed {
        Ok(mut profile) => {
            if let Some(canonical_name) = fallback_name {
                profile.name = canonical_name.to_string();
            }
            if let Some(description) = fallback_description.filter(|value| !value.trim().is_empty())
            {
                profile.description = description.to_string();
            }
            if registry.profiles.contains_key(&profile.name) {
                return;
            }
            let format = extension.unwrap_or_default().to_string();
            registry.insert_discovered(profile, path.to_path_buf(), format);
        }
        Err(error) => {
            warn!(path = %path.display(), error = %error, "failed to parse agent profile")
        }
    }
}

impl AgentRegistry {
    fn insert_discovered(&mut self, profile: AgentProfile, source_path: PathBuf, format: String) {
        let name = profile.name.clone();
        self.profiles.insert(
            name.clone(),
            RegisteredAgent {
                info: AgentInfo {
                    name,
                    description: profile.description.clone(),
                    format,
                    source_path,
                    model: profile.model.clone(),
                    mode: profile.mode.clone(),
                },
                profile,
            },
        );
    }
}

#[derive(Deserialize)]
struct CodexAgentProfile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    developer_instructions: Option<String>,
}

fn parse_codex_agent(
    content: &str,
    fallback_name: Option<&str>,
) -> Result<AgentProfile, AgentError> {
    let profile: CodexAgentProfile = toml::from_str(content)
        .map_err(|error| AgentError::Serialization(format!("invalid Codex agent TOML: {error}")))?;
    let name = profile
        .name
        .or_else(|| fallback_name.map(str::to_string))
        .ok_or_else(|| {
            AgentError::Serialization("Codex agent profile is missing a name".to_string())
        })?;
    let description = profile.description.unwrap_or_default();
    let system_prompt = profile.developer_instructions.unwrap_or_default();
    Ok(AgentProfile {
        name,
        description,
        model: profile.model,
        mode: None,
        tools: None,
        disallowed_tools: None,
        system_prompt,
    })
}

fn codex_agent_configs(workspace_root: &Path, codex_home: &Path) -> Vec<PathBuf> {
    let mut paths = vec![workspace_root.join(".codex/config.toml")];
    paths.push(codex_home.join("config.toml"));
    paths
}

fn discover_codex_config(config_path: &Path, registry: &mut AgentRegistry) {
    let Ok(text) = std::fs::read_to_string(config_path) else {
        return;
    };
    let Ok(config) = text.parse::<toml::Value>() else {
        warn!(path = %config_path.display(), "failed to parse Codex config for agent references");
        return;
    };
    let Some(agents) = config.get("agents").and_then(toml::Value::as_table) else {
        return;
    };
    for (name, definition) in agents {
        let Some(relative) = definition.get("config_file").and_then(toml::Value::as_str) else {
            continue;
        };
        let description = definition.get("description").and_then(toml::Value::as_str);
        let path = config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(relative);
        if !path.is_file() {
            warn!(agent = %name, path = %path.display(), "Codex agent config_file does not exist");
            continue;
        }
        let resolved_path = path.canonicalize().unwrap_or(path);
        // The config table key is the canonical lookup name, even if the
        // referenced file declares a different internal name.
        discover_profile_file_with_fallback(&resolved_path, Some(name), description, registry);
    }
}

#[cfg(test)]
#[path = "agent_registry_tests.rs"]
mod tests;
