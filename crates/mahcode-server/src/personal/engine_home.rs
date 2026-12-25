//! Private directories for the CLI engines of a locked bot.
//!
//! `agy` and `codex` run hooks and start servers found in their working
//! directory and config directory, with the owner's rights, and a bot can write
//! in its folder. So a locked session gets its own of both, outside that folder
//! and rewritten at every launch:
//!
//! - `gemini/` or `codex/`: the engine's config directory, holding one MCP
//!   server (this daemon, under a scoped token) and the conversations.
//! - `workspace/`: an empty working directory.
//!
//! A resumed conversation can bring back the working directory it started in,
//! so only conversations kept here are resumed while locked.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use mahcode_core::SessionId;
use serde_json::Value;

use crate::dispatch_external::ExternalEngineKind;

/// The name mahcode's server goes by in every engine.
pub(crate) const SERVER: &str = "local-mahcode";

fn base(data_dir: &Path) -> PathBuf {
    data_dir.join("locked-engines")
}

/// One session's private directories.
#[derive(Debug, Clone)]
pub(crate) struct Home {
    root: PathBuf,
}

impl Home {
    pub(crate) fn of(data_dir: &Path, session_id: SessionId) -> Self {
        Self { root: base(data_dir).join(session_id.to_string()) }
    }

    pub(crate) fn current(session_id: SessionId) -> Self {
        Self::of(&crate::daemon::default_data_dir(), session_id)
    }

    pub(crate) fn gemini(&self) -> PathBuf {
        self.root.join("gemini")
    }

    pub(crate) fn codex(&self) -> PathBuf {
        self.root.join("codex")
    }

    pub(crate) fn workspace(&self) -> PathBuf {
        self.root.join("workspace")
    }

    fn has_conversation(&self, engine: ExternalEngineKind, id: &str) -> bool {
        match engine {
            ExternalEngineKind::Antigravity => {
                let dir = self.gemini().join("antigravity-cli/conversations");
                ["db", "pb"].iter().any(|ext| dir.join(format!("{id}.{ext}")).exists())
            }
            ExternalEngineKind::Codex => {
                crate::codex_rollout::find_rollout_in(&self.codex().join("sessions"), id).is_some()
            }
            ExternalEngineKind::ClaudeCode => false,
        }
    }

    /// Whether this launch may resume conversation `id`. Locked and unlocked
    /// conversations of `agy` and `codex` never cross over.
    pub(crate) fn may_resume(&self, engine: ExternalEngineKind, locked: bool, id: &str) -> bool {
        engine == ExternalEngineKind::ClaudeCode || locked == self.has_conversation(engine, id)
    }

    /// The directory itself and an empty working directory.
    pub(crate) fn reset_workspace(&self) -> std::io::Result<()> {
        private_dir(&self.root)?;
        remove(&self.workspace())?;
        private_dir(&self.workspace())?;
        // Stops the search for project settings from walking up.
        private_dir(&self.workspace().join(".git"))
    }
}

/// Every session's private directories.
fn all(data_dir: &Path) -> impl Iterator<Item = Home> {
    std::fs::read_dir(base(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| Home { root: entry.path() })
}

/// The log directory of an `agy` conversation kept in a private directory.
pub(crate) fn transcript_dir(data_dir: &Path, conversation_id: &str) -> Option<PathBuf> {
    // An id is one path component, never a way out.
    if conversation_id.is_empty() || conversation_id.contains(['/', '\\', '.']) {
        return None;
    }
    all(data_dir).find_map(|home| {
        let dir = home
            .gemini()
            .join("antigravity-cli/brain")
            .join(conversation_id)
            .join(".system_generated/logs");
        dir.is_dir().then_some(dir)
    })
}

/// The rollout file of a `codex` thread kept in a private directory.
pub(crate) fn rollout(data_dir: &Path, thread_id: &str) -> Option<PathBuf> {
    all(data_dir).find_map(|home| {
        crate::codex_rollout::find_rollout_in(&home.codex().join("sessions"), thread_id)
    })
}

/// Drop what a deleted session kept.
pub(crate) fn forget(data_dir: &Path, session_id: SessionId) {
    if let Err(error) = remove(&Home::of(data_dir, session_id).root) {
        tracing::warn!(%session_id, %error, "could not delete a locked session's directory");
    }
}

/// What the model is told about its tools. `agy` names MCP tools without their
/// arguments and cannot read its schema files, so they are spelled out.
pub(crate) fn tool_note(engine: ExternalEngineKind, tools: &[Value], web: bool) -> Option<String> {
    let mut note = match engine {
        ExternalEngineKind::ClaudeCode => return None,
        ExternalEngineKind::Codex => return Some(format!(
            "[mahcode: you have no shell of your own and your patch tool cannot write. Do files and commands with the `{SERVER}` MCP tools (read, write, edit, shell, ...). Relative paths are inside your folder.]"
        )),
        ExternalEngineKind::Antigravity => format!(
            "[mahcode: your own file, command, browser and subagent tools are off. Do everything with `call_mcp_tool`, ServerName `{SERVER}`, and the ToolName and Arguments below (* = required). Don't look for tool schema files. Relative paths are inside your folder."
        ),
    };
    if web {
        note.push_str(" Search the web with `search_web`.");
    }
    note.push('\n');
    for tool in tools {
        let Some(name) = tool["name"].as_str() else { continue };
        let about = tool["description"].as_str().unwrap_or_default();
        let about = about.lines().next().unwrap_or_default();
        let about = about.split(". ").next().unwrap_or_default();
        note.push_str(&format!("- {name}({}): {about}\n", parameters(&tool["inputSchema"])));
    }
    note.push(']');
    Some(note)
}

fn parameters(schema: &Value) -> String {
    let Some(properties) = schema["properties"].as_object() else {
        return String::new();
    };
    let required = |name: &str| {
        schema["required"].as_array().is_some_and(|list| list.iter().any(|r| r == name))
    };
    let mut list: Vec<(bool, String)> = properties
        .iter()
        .map(|(name, property)| {
            let star = if required(name) { "*" } else { "" };
            (!required(name), format!("{name}{star}: {}", kind(property)))
        })
        .collect();
    list.sort_by_key(|(optional, _)| *optional);
    list.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join(", ")
}

/// A parameter's type: short for scalars, otherwise its JSON Schema, whose
/// descriptions say how to fill a nested argument.
fn kind(property: &Value) -> String {
    if let Some(values) = property["enum"].as_array() {
        return values.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("|");
    }
    match property["type"].as_str() {
        Some(simple @ ("string" | "integer" | "number" | "boolean")) => simple.to_string(),
        _ => property.to_string(),
    }
}

pub(crate) fn private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Delete a file, link or tree; a link is never followed.
pub(crate) fn remove(path: &Path) -> std::io::Result<()> {
    let result = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Delete everything in `dir` but the entries `keep` names.
pub(crate) fn clear(dir: &Path, keep: impl Fn(&str) -> bool) -> std::io::Result<()> {
    private_dir(dir)?;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !keep(&entry.file_name().to_string_lossy()) {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// A new file only the owner can read, replacing whatever was there.
pub(crate) fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    remove(path)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

/// Make the user's sign-in file `from`, when there is one, appear at `to`.
pub(crate) fn share_login(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    remove(to)?;
    #[cfg(unix)]
    return std::os::unix::fs::symlink(from, to);
    #[cfg(not(unix))]
    return std::fs::copy(from, to).map(drop);
}
