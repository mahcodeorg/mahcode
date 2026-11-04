//! Project-local watchdog settings loaded from `.mc/watchdog.md`.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

/// Watchdog policy. Presence of the file enables the stop-mode evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchdogSettings {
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
            frequency: None,
            context_messages: default_context_messages(),
            model: None,
        }
    }
}

fn default_context_messages() -> usize {
    20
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
}

fn split_frontmatter(content: &str) -> Result<(&str, &str), WatchdogSettingsError> {
    let Some(content) = content.strip_prefix("---\n") else {
        return Ok(("", content));
    };
    if let Some(body) = content.strip_prefix("---\n") {
        return Ok(("", body));
    }
    let index = content.find("\n---\n").ok_or_else(|| {
        WatchdogSettingsError::Invalid("YAML frontmatter must end with `---`".into())
    })?;
    Ok((&content[..index], &content[index + 5..]))
}

#[cfg(test)]
#[path = "watchdog_config_tests.rs"]
mod tests;
