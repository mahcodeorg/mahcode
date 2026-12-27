//! Project-local settings for `/handoff` loaded from `.mc/handoff.md`.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

/// Parsed `.mc/handoff.md` settings. Absent file or empty body uses the built-in prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HandoffSettings {
    pub model: Option<String>,
    pub prompt: Option<String>,
}

#[derive(Debug, Error)]
pub enum HandoffSettingsError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid .mc/handoff.md: {0}")]
    Invalid(String),
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frontmatter {
    #[serde(default)]
    model: Option<String>,
}

impl HandoffSettings {
    /// Load settings from `<workspace>/.mc/handoff.md`; absence means defaults.
    pub fn load(workspace_root: &Path) -> Result<Self, HandoffSettingsError> {
        let path = workspace_root.join(".mc").join("handoff.md");
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => return Err(HandoffSettingsError::Io { path, source }),
        };
        Self::parse(&content)
    }

    /// Parse optional YAML frontmatter and use the Markdown body as the custom handoff prompt.
    pub fn parse(content: &str) -> Result<Self, HandoffSettingsError> {
        let (frontmatter_str, body) = split_optional_frontmatter(content)?;
        let frontmatter: Frontmatter = if frontmatter_str.trim().is_empty() {
            Frontmatter::default()
        } else {
            serde_yaml::from_str(frontmatter_str)
                .map_err(|error| HandoffSettingsError::Invalid(error.to_string()))?
        };
        let model = frontmatter.model.map(|m| m.trim().to_string());
        if model.as_ref().is_some_and(String::is_empty) {
            return Err(HandoffSettingsError::Invalid(
                "model must be a non-empty model ID".into(),
            ));
        }
        let prompt = (!body.trim().is_empty()).then(|| body.trim().to_string());
        Ok(Self { model, prompt })
    }
}

fn split_optional_frontmatter(content: &str) -> Result<(&str, &str), HandoffSettingsError> {
    let normalized = content.strip_prefix('\u{feff}').unwrap_or(content);
    let Some(rest) = normalized
        .strip_prefix("---\n")
        .or_else(|| normalized.strip_prefix("---\r\n"))
    else {
        return Ok(("", normalized));
    };
    if let Some(body) = rest
        .strip_prefix("---\n")
        .or_else(|| rest.strip_prefix("---\r\n"))
    {
        return Ok(("", body));
    }
    let mut offset = 0;
    while let Some(rel) = rest[offset..].find("\n---") {
        let index = offset + rel;
        let after = &rest[index + 4..];
        if let Some(body) = after
            .strip_prefix('\n')
            .or_else(|| after.strip_prefix("\r\n"))
        {
            let frontmatter = rest[..index].strip_suffix('\r').unwrap_or(&rest[..index]);
            return Ok((frontmatter, body));
        }
        offset = index + 4;
    }
    if let Some(stripped) = rest.strip_suffix("\n---") {
        return Ok((stripped.strip_suffix('\r').unwrap_or(stripped), ""));
    }
    Err(HandoffSettingsError::Invalid(
        "YAML frontmatter must end with `---`".into(),
    ))
}

#[cfg(test)]
#[path = "handoff_config_tests.rs"]
mod tests;
