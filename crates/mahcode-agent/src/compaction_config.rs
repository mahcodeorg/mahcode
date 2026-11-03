//! Project-local settings for manual and automatic context compaction.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

/// Parsed `.mc/compact.md` settings. An empty document uses the built-in prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompactionSettings {
    pub model: Option<String>,
    pub context_limit: Option<usize>,
    pub prompt: Option<String>,
}

#[derive(Debug, Error)]
pub enum CompactionSettingsError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid .mc/compact.md: {0}")]
    Invalid(String),
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frontmatter {
    #[serde(default)]
    model: Option<String>,
    #[serde(default, deserialize_with = "deserialize_context_limit")]
    context_limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ContextLimitValue {
    Number(u64),
    Text(String),
}

fn deserialize_context_limit<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(value) = Option::<ContextLimitValue>::deserialize(deserializer)? else {
        return Ok(None);
    };
    match value {
        ContextLimitValue::Number(value) => usize::try_from(value)
            .ok()
            .filter(|value| *value > 0)
            .map(Some)
            .ok_or_else(|| {
                serde::de::Error::custom("context_limit must be a positive token count")
            }),
        ContextLimitValue::Text(value) if value.trim().is_empty() => Ok(None),
        ContextLimitValue::Text(_) => Err(serde::de::Error::custom(
            "context_limit must be a positive integer or empty",
        )),
    }
}

impl CompactionSettings {
    /// Load settings from `<workspace>/.mc/compact.md`; absence means defaults.
    pub fn load(workspace_root: &Path) -> Result<Self, CompactionSettingsError> {
        let path = workspace_root.join(".mc").join("compact.md");
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => return Err(CompactionSettingsError::Io { path, source }),
        };
        Self::parse(&content)
    }

    /// Parse frontmatter and use the Markdown body as the custom compaction prompt.
    pub fn parse(content: &str) -> Result<Self, CompactionSettingsError> {
        let (frontmatter, body) = split_frontmatter(content)?;
        let frontmatter: Frontmatter = if frontmatter.trim().is_empty() {
            Frontmatter::default()
        } else {
            serde_yaml::from_str(frontmatter)
                .map_err(|error| CompactionSettingsError::Invalid(error.to_string()))?
        };
        let model = frontmatter.model.map(|model| model.trim().to_string());
        if model.as_ref().is_some_and(String::is_empty) {
            return Err(CompactionSettingsError::Invalid(
                "model must be a non-empty model ID".into(),
            ));
        }
        let prompt = (!body.trim().is_empty()).then(|| body.trim().to_string());
        Ok(Self {
            model,
            context_limit: frontmatter.context_limit,
            prompt,
        })
    }
}

fn split_frontmatter(content: &str) -> Result<(&str, &str), CompactionSettingsError> {
    let content = content.strip_prefix("---\n").ok_or_else(|| {
        CompactionSettingsError::Invalid("file must begin with YAML frontmatter (`---`)".into())
    })?;
    if let Some(body) = content.strip_prefix("---\n") {
        return Ok(("", body));
    }
    let index = content.find("\n---\n").ok_or_else(|| {
        CompactionSettingsError::Invalid("YAML frontmatter must end with `---`".into())
    })?;
    Ok((&content[..index], &content[index + 5..]))
}

#[cfg(test)]
#[path = "compaction_config_tests.rs"]
mod tests;
