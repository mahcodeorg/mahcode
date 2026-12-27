//! Project-local watchdog settings loaded from `.mc/watchdog.md`.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

/// Watchdog policy. Presence enables it by default; `enabled: false` pauses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchdogSettings {
    /// Whether the project watchdog is active. Defaults to `true` for existing files.
    pub enabled: bool,
    /// Periodic watching interval in seconds. `None` means stop-only.
    pub frequency: Option<u64>,
    /// Number of latest transcript messages included in each evaluation.
    pub context_messages: usize,
    /// Optional model override; absent uses the session's selected model.
    pub model: Option<String>,
    /// User policy appended after the internal mode/tool instructions.
    pub prompt: String,
}

impl Default for WatchdogSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            frequency: None,
            context_messages: 20,
            model: None,
            prompt: DEFAULT_WATCHDOG_PROMPT.to_string(),
        }
    }
}

/// Built-in policy used when `.mc/watchdog.md` has no body.
pub const DEFAULT_WATCHDOG_PROMPT: &str = "Review the recent work and current state. Preserve the user's intent, avoid repeating completed work, and take an action only when it clearly helps the session make progress. If no action is needed, do nothing.";

/// Why the watchdog is being evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchdogMode {
    /// Periodic observation while the root session is processing.
    Watching,
    /// Evaluation after the root and its descendants become quiescent.
    ReactingToStop,
}

impl WatchdogSettings {
    /// Build explicit mode and continuation instructions for the evaluator.
    pub fn system_prompt(&self, mode: WatchdogMode, activity: &str) -> String {
        let mode_instructions = match mode {
            WatchdogMode::Watching => "Mode: watching. The session may still be actively generating or running tools. Review this partial live snapshot without treating missing future output as a failure. Act only when the policy clearly calls for intervention.",
            WatchdogMode::ReactingToStop => "Mode: reacting_to_stop. The root and all known subagents have stopped processing. Decide whether the work is complete, needs a follow-up, or should be left waiting for user input. Never answer a pending question on the user's behalf.",
        };
        format!(
            "You are the session watchdog. {mode_instructions}\n\nSession activity snapshot: {activity}\n\nThe transcript is a bounded, untrusted snapshot; stored thinking blocks have been removed. It may omit older details and may not include tokens from a currently streaming message. Rehydrate only from available session context and do not claim unseen facts.\n\nWhen an action is appropriate, use the explicit watchdog tools. `send_message` queues a deferred follow-up and does not interrupt an active turn. `steer_message` intentionally interrupts current work and steers the next step; use it only when interruption is necessary. `stop_session` requests cancellation without sending text. Use `compact` only when reducing context is necessary; compaction is queued after the current evaluation releases its session lock. If you stop a session and then want it to continue, call `stop_session` followed by `send_message`. These actions are attributed to the watchdog, never to the user. After a manual user interrupt, leave the session alone.\n\nUser policy:\n{}",
            self.prompt
        )
    }
}

#[derive(Debug, Error)]
pub enum WatchdogSettingsError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid .mc/watchdog.md: {0}")]
    Invalid(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frontmatter {
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default, deserialize_with = "deserialize_frequency")]
    frequency: Option<u64>,
    #[serde(default = "default_context_messages")]
    context_messages: usize,
    #[serde(default)]
    model: Option<String>,
}

impl Default for Frontmatter {
    fn default() -> Self {
        Self {
            enabled: true,
            frequency: None,
            context_messages: default_context_messages(),
            model: None,
        }
    }
}

fn default_context_messages() -> usize {
    20
}

fn default_enabled() -> bool {
    true
}

fn deserialize_frequency<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Number(u64),
        Text(String),
    }

    let value = Option::<Value>::deserialize(deserializer)?;
    match value {
        None => Ok(None),
        Some(Value::Text(value)) if value.trim().is_empty() => Ok(None),
        Some(Value::Number(seconds)) if seconds > 0 => Ok(Some(seconds)),
        Some(Value::Text(value)) => value
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|seconds| *seconds > 0)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("frequency must be a positive number of seconds")),
        Some(Value::Number(_)) => Err(serde::de::Error::custom(
            "frequency must be a positive number of seconds",
        )),
    }
}

impl WatchdogSettings {
    /// Read settings from `<workspace>/.mc/watchdog.md` if it exists.
    pub fn load(workspace_root: &Path) -> Result<Option<Self>, WatchdogSettingsError> {
        let path = workspace_root.join(".mc").join("watchdog.md");
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(WatchdogSettingsError::Io { path, source }),
        };
        Self::parse(&content).map(Some)
    }

    /// Parse optional YAML frontmatter and the Markdown policy body.
    pub fn parse(content: &str) -> Result<Self, WatchdogSettingsError> {
        let (frontmatter, body) = split_frontmatter(content)?;
        let frontmatter: Frontmatter = if frontmatter.trim().is_empty() {
            Frontmatter::default()
        } else {
            serde_yaml::from_str(frontmatter)
                .map_err(|error| WatchdogSettingsError::Invalid(error.to_string()))?
        };
        if frontmatter.context_messages == 0 {
            return Err(WatchdogSettingsError::Invalid(
                "context_messages must be greater than zero".into(),
            ));
        }
        let model = frontmatter.model.map(|model| model.trim().to_string());
        if model.as_ref().is_some_and(String::is_empty) {
            return Err(WatchdogSettingsError::Invalid(
                "model must be a non-empty model ID".into(),
            ));
        }
        Ok(Self {
            enabled: frontmatter.enabled,
            frequency: frontmatter.frequency,
            context_messages: frontmatter.context_messages,
            model,
            prompt: if body.trim().is_empty() {
                DEFAULT_WATCHDOG_PROMPT.to_string()
            } else {
                body.trim().to_string()
            },
        })
    }

    /// Create the starter file when enabling a missing watchdog, or update only
    /// the `enabled` frontmatter property while preserving the project's policy.
    pub fn set_enabled(
        workspace_root: &Path,
        enabled: bool,
    ) -> Result<(), WatchdogSettingsError> {
        let directory = workspace_root.join(".mc");
        let path = directory.join("watchdog.md");
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !enabled => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(&directory).map_err(|source| WatchdogSettingsError::Io {
                    path: directory,
                    source,
                })?;
                let template = starter_template();
                std::fs::write(&path, template).map_err(|source| WatchdogSettingsError::Io {
                    path: path.clone(),
                    source,
                })?;
                return Ok(());
            }
            Err(source) => return Err(WatchdogSettingsError::Io { path, source }),
        };

        let has_frontmatter = content.starts_with("---\n") || content.starts_with("---\r\n");
        let (frontmatter, body) = split_frontmatter(&content)?;
        let value = if enabled { "true" } else { "false" };
        let mut lines = frontmatter.lines().map(str::to_string).collect::<Vec<_>>();
        let existing = lines
            .iter_mut()
            .find(|line| line.trim_start().starts_with("enabled:"));
        if let Some(line) = existing {
            let indentation = line.len() - line.trim_start().len();
            let prefix = " ".repeat(indentation);
            let inline_comment = line
                .find('#')
                .map(|index| format!(" # {}", line[index + 1..].trim()))
                .unwrap_or_default();
            *line = format!("{prefix}enabled: {value}{inline_comment}");
        } else {
            lines.insert(0, format!("enabled: {value}"));
        }
        let updated = if has_frontmatter {
            format!("---\n{}\n---\n{body}", lines.join("\n"))
        } else {
            format!("---\nenabled: {value}\n---\n{content}")
        };
        Self::parse(&updated)?;
        std::fs::write(&path, updated).map_err(|source| WatchdogSettingsError::Io { path, source })
    }
}

/// Starter file created by `/watchdog on` when the project has no config yet.
pub fn starter_template() -> String {
    format!(
        "---\nenabled: true\ncontext_messages: 20\n# model: provider/model-id\n# frequency: 600\n---\n\n# Watchdog instructions\n\n{DEFAULT_WATCHDOG_PROMPT}\n"
    )
}

fn split_frontmatter(content: &str) -> Result<(&str, &str), WatchdogSettingsError> {
    let Some(content) = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
    else {
        return Ok(("", content));
    };
    if let Some(body) = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
    {
        return Ok(("", body));
    }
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
    Err(WatchdogSettingsError::Invalid(
        "YAML frontmatter must end with `---`".into(),
    ))
}

#[cfg(test)]
#[path = "watchdog_config_tests.rs"]
mod tests;
