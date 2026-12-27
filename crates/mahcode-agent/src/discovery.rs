//! Workspace instruction, agent, and skill discovery.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

use mahcode_core::{active_skill_mention, skill_name_is_safe};

const MAX_FRONTMATTER_BYTES: u64 = 64 * 1024;

/// Metadata returned to clients for a discovered skill. The file body remains
/// server-side and is read only when a recognized mention is submitted.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub source_dir: PathBuf,
}

#[derive(Clone, Debug)]
struct SkillDefinition {
    info: SkillInfo,
    file: Option<PathBuf>,
    embedded_body: Option<String>,
}

/// Full instructions for a skill loaded on demand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSkill {
    pub info: SkillInfo,
    pub instructions: String,
}

/// Effective skills indexed by exact name. Earlier search roots have priority.
#[derive(Clone, Debug, Default)]
pub struct SkillRegistry {
    skills: HashMap<String, SkillDefinition>,
}

impl SkillRegistry {
    /// Discover valid `<root>/<name>/SKILL.md` definitions in precedence order.
    pub fn discover(workspace_root: &Path) -> Self {
        Self::discover_with_config(workspace_root, &mahcode_config_dir())
    }

    /// [`Self::discover`] with an explicit mahcode config directory.
    pub(crate) fn discover_with_config(workspace_root: &Path, config: &Path) -> Self {
        let opencode = user_home().join(".config").join("opencode");
        let roots = [
            workspace_root.join(".mc").join("skills"),
            workspace_root.join(".mahcode").join("skills"),
            config.join("skills"),
            workspace_root.join(".opencode").join("skills"),
            workspace_root.join(".agents").join("skills"),
            codex_skills_dir(),
            opencode.join("skills"),
            user_home().join(".agents").join("skills"),
        ];
        let mut registry = Self::default();
        for root in roots {
            registry.discover_root(&root);
        }
        registry.discover_builtins(config);
        registry
    }

    fn discover_root(&mut self, root: &Path) {
        let Ok(entries) = std::fs::read_dir(root) else {
            return;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let dir = entry.path();
            let file = dir.join("SKILL.md");
            let Ok(frontmatter) = read_frontmatter(&file) else {
                warn!(path = %file.display(), "skill definition has invalid frontmatter");
                continue;
            };
            let Ok(metadata) = serde_yaml::from_str::<SkillFrontmatter>(&frontmatter) else {
                warn!(path = %file.display(), "skill definition has invalid YAML");
                continue;
            };
            let name = metadata.name;
            let directory_name = dir
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if !skill_name_is_safe(&name)
                || name != directory_name
                || metadata.description.trim().is_empty()
                || self.skills.contains_key(&name)
            {
                warn!(path = %file.display(), skill_name = %name, directory = directory_name, "skill name must be safe and match its directory");
                continue;
            }
            self.skills.insert(
                name.clone(),
                SkillDefinition {
                    info: SkillInfo {
                        name,
                        description: metadata.description,
                        source_dir: dir,
                    },
                    file: Some(file),
                    embedded_body: None,
                },
            );
        }
    }

    fn discover_builtins(&mut self, config: &Path) {
        self.register_embedded(
            "agent-authoring",
            "bundled://mahcode/skills/agent-authoring",
            include_str!("../skills/agent-authoring/SKILL.md"),
        );
        self.register_embedded(
            "skill-authoring",
            "bundled://mahcode/skills/skill-authoring",
            include_str!("../skills/skill-authoring/SKILL.md"),
        );
        self.register_embedded(
            "compact-authoring",
            "bundled://mahcode/skills/compact-authoring",
            include_str!("../skills/compact-authoring/SKILL.md"),
        );
        self.register_embedded(
            "watchdog-authoring",
            "bundled://mahcode/skills/watchdog-authoring",
            include_str!("../skills/watchdog-authoring/SKILL.md"),
        );
        self.register_embedded(
            "automations",
            "bundled://mahcode/skills/automations",
            include_str!("../skills/automations/SKILL.md"),
        );
        // Same check as `mahcode_browser::tools::browser_tools_enabled`
        // (`<config>/browser` is the extension's socket directory); kept
        // inline so this crate does not depend on mahcode-browser.
        if config.join("browser").is_dir() {
            self.register_embedded(
                "browser",
                "bundled://mahcode/skills/browser",
                include_str!("../skills/browser/SKILL.md"),
            );
        }
    }

    fn register_embedded(&mut self, directory: &str, source: &str, markdown: &str) {
        let Ok((frontmatter, body)) = split_frontmatter(markdown) else {
            return;
        };
        let Ok(metadata) = serde_yaml::from_str::<SkillFrontmatter>(frontmatter) else {
            return;
        };
        if metadata.name != directory
            || !skill_name_is_safe(&metadata.name)
            || metadata.description.trim().is_empty()
            || self.skills.contains_key(&metadata.name)
        {
            return;
        }

        self.skills.insert(
            metadata.name.clone(),
            SkillDefinition {
                info: SkillInfo {
                    name: metadata.name,
                    description: metadata.description,
                    source_dir: PathBuf::from(source),
                },
                file: None,
                embedded_body: Some(body.trim_start().to_string()),
            },
        );
    }

    /// Return visible metadata sorted by name for stable API/autocomplete output.
    pub fn list(&self) -> Vec<SkillInfo> {
        let mut skills: Vec<_> = self
            .skills
            .values()
            .map(|skill| skill.info.clone())
            .collect();
        skills.sort_by(|left, right| left.name.cmp(&right.name));
        skills
    }

    /// Load one skill's instructions by exact name.
    /// The caller cannot provide a path, so this cannot escape discovered
    /// skill roots.
    pub fn load(&self, name: &str) -> std::io::Result<Option<LoadedSkill>> {
        let Some(skill) = self.skills.get(name) else {
            return Ok(None);
        };
        let body = match (&skill.file, &skill.embedded_body) {
            (Some(path), _) => read_skill_body(path)?,
            (None, Some(body)) => body.clone(),
            (None, None) => return Ok(None),
        };
        Ok(Some(LoadedSkill {
            info: skill.info.clone(),
            instructions: body,
        }))
    }

    /// Build system-context text for exact skill mentions in a new user
    /// message. Repeated names are included once; unknown mentions are ignored.
    pub fn selected_context(&self, message: &str) -> String {
        const MAX_SKILLS: usize = 8;

        let mut selected = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = 0;
        while cursor <= message.len() && selected.len() < MAX_SKILLS {
            let Some(mention) = active_skill_mention(message, cursor) else {
                // Advance on a UTF-8 boundary so every potential mention can be found.
                if cursor == message.len() {
                    break;
                }
                cursor += message[cursor..].chars().next().unwrap().len_utf8();
                continue;
            };
            if mention.end >= message.len() {
                cursor = message.len();
            } else {
                let next = message[mention.end..].chars().next().unwrap();
                cursor = mention.end + next.len_utf8();
            }
            if mention.query.is_empty() || !seen.insert(mention.query.clone()) {
                if mention.end >= message.len() {
                    break;
                }
                continue;
            }
            if let Some(skill) = self.skills.get(&mention.query) {
                selected.push(skill);
            }
        }

        let mut sections = Vec::new();
        for skill in selected {
            let Ok(Some(loaded)) = self.load(&skill.info.name) else {
                continue;
            };
            if loaded.instructions.trim().is_empty() {
                continue;
            }
            sections.push(format!(
                "\n\n--- selected skill: {} ---\n{}",
                skill.info.name, loaded.instructions
            ));
        }
        sections.join("")
    }
}

/// Select the manager instruction file, or the child-specific file with a
/// deterministic fallback to manager instructions.
pub fn instruction_files(workspace_root: &Path, child: bool) -> Vec<PathBuf> {
    if child {
        if let Some(path) = first_existing(workspace_root, &["SUBAGENTS.md", "SubAgents.md"]) {
            return vec![path];
        }
    }
    first_existing(workspace_root, &["AGENTS.md", "Agents.md"])
        .into_iter()
        .collect()
}

/// Agent discovery directories in high-to-low precedence order.
pub(crate) fn agent_directories(
    workspace_root: &Path,
    explicit_global: Option<&Path>,
    codex_home: &Path,
) -> Vec<PathBuf> {
    let global_mahcode = explicit_global
        .map(PathBuf::from)
        .unwrap_or_else(|| mahcode_config_dir().join("agents"));
    let global_opencode = explicit_global
        .map(|path| path.join("opencode").join("agents"))
        .unwrap_or_else(|| user_home().join(".config").join("opencode").join("agents"));
    let global_claude = explicit_global
        .map(|path| path.join("claude").join("agents"))
        .unwrap_or_else(|| user_home().join(".claude").join("agents"));
    vec![
        workspace_root.join(".mc").join("agents"),
        workspace_root.join(".mahcode").join("agents"),
        workspace_root.join(".claude").join("agents"),
        workspace_root.join(".codex").join("agents"),
        workspace_root.join(".opencode").join("agents"),
        workspace_root.join(".opencode").join("agent"),
        global_mahcode,
        global_claude,
        codex_home.join("agents"),
        global_opencode,
    ]
}

/// Mahcode config directory honoring XDG_CONFIG_HOME.
pub fn mahcode_config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home().join(".config"))
        .join("mahcode")
}

fn codex_skills_dir() -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home().join(".codex"))
        .join("skills")
}

fn user_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn first_existing(root: &Path, candidates: &[&str]) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file())
        .map(|path| path.strip_prefix(root).unwrap_or(&path).to_path_buf())
}

fn split_frontmatter(content: &str) -> Result<(&str, &str), ()> {
    let content = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
        .ok_or(())?;
    let mut offset = 0;
    while let Some(rel) = content[offset..].find("\n---") {
        let pos = offset + rel;
        let after = &content[pos + 4..];
        if let Some(body) = after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
        {
            let frontmatter = content[..pos].strip_suffix('\r').unwrap_or(&content[..pos]);
            return Ok((frontmatter, body));
        }
        offset = pos + 4;
    }
    Err(())
}

fn read_frontmatter(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FRONTMATTER_BYTES)
        .read_to_end(&mut bytes)?;
    let content = String::from_utf8_lossy(&bytes);
    split_frontmatter(&content)
        .map(|(frontmatter, _)| frontmatter.to_owned())
        .map_err(|()| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid skill frontmatter")
        })
}

fn read_skill_body(path: &Path) -> std::io::Result<String> {
    let content = std::fs::read_to_string(path)?;
    split_frontmatter(&content)
        .map(|(_, body)| body.to_owned())
        .map_err(|()| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid skill frontmatter")
        })
}

#[derive(Deserialize)]
struct SkillFrontmatter {
    name: String,
    description: String,
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
