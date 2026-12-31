//! Permission mode contract and HTTP calls (`GET`/`PATCH /api/sessions/{id}`).

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

use crate::model::settings::api::{call_json, encode, read_only};
use crate::model::source::Source;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    Ask,
    AcceptEdits,
    FullAccess,
}

pub const DEFAULT_PERMISSION_MODE: PermissionMode = PermissionMode::FullAccess;

pub const ALL_PERMISSION_MODES: [PermissionMode; 3] = [
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::FullAccess,
];

pub const CODEX_PERMISSION_MODES: [PermissionMode; 2] =
    [PermissionMode::AcceptEdits, PermissionMode::FullAccess];

/// Returns `true` when `model_id` routes to the Codex engine (`codex/` or `codex-cli/`).
pub fn is_codex_model(model_id: &str) -> bool {
    let lower = model_id.to_ascii_lowercase();
    lower.starts_with("codex/") || lower.starts_with("codex-cli/")
}

/// Permission modes offered in the new-session draft picker for `model` and current `picked` mode.
///
/// Codex does not support `Ask`, so it is hidden unless the user already picked it before
/// switching to a Codex model (a stricter choice is never silently loosened).
pub fn draft_permission_modes(
    model: Option<&str>,
    picked: Option<PermissionMode>,
) -> &'static [PermissionMode] {
    if picked == Some(PermissionMode::Ask) || !model.is_some_and(is_codex_model) {
        &ALL_PERMISSION_MODES
    } else {
        &CODEX_PERMISSION_MODES
    }
}

impl PermissionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask for approval",
            Self::AcceptEdits => "Accept edits",
            Self::FullAccess => "Full access",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Ask => "Ask before editing files or running commands",
            Self::AcceptEdits => "Auto-approve file edits; ask before running commands",
            Self::FullAccess => "Run tools and commands without asking",
        }
    }

    pub fn is_full_access(self) -> bool {
        matches!(self, Self::FullAccess)
    }
}

fn nullable_modes<'de, D>(de: D) -> Result<Vec<PermissionMode>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Vec<PermissionMode>>::deserialize(de)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SessionPermissionInfo {
    pub permission_mode: Option<PermissionMode>,
    pub effective_permission_mode: Option<PermissionMode>,
    #[serde(deserialize_with = "nullable_modes")]
    pub permission_modes: Vec<PermissionMode>,
    pub compacting: bool,
    #[serde(rename = "migration", deserialize_with = "present")]
    pub migrating: bool,
}

fn present<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    Ok(Option::<serde::de::IgnoredAny>::deserialize(de)?.is_some())
}

impl SessionPermissionInfo {
    pub fn effective(&self) -> PermissionMode {
        self.effective_permission_mode
            .unwrap_or(DEFAULT_PERMISSION_MODE)
    }
}

pub fn fetch_session_permission(
    source: &Source,
    session_id: &str,
) -> Result<SessionPermissionInfo, String> {
    match source {
        Source::Daemon(client) => {
            let path = format!("/api/sessions/{}", encode(session_id));
            call_json(client, "GET", &path, None, 30, "session").map_err(|e| e.message)
        }
        Source::Fixtures(dir) => Ok(fixture_session_permission(dir, session_id)),
    }
}

/// Sends `PATCH /api/sessions/{id}` with `{"permission_mode": ...}` (`null` resets to inherit).
pub fn patch_session_permission(
    source: &Source,
    session_id: &str,
    permission_mode: Option<PermissionMode>,
) -> Result<(), String> {
    let Source::Daemon(client) = source else {
        return Err(read_only().message);
    };
    let path = format!("/api/sessions/{}", encode(session_id));
    let body = json!({ "permission_mode": permission_mode });
    call_json::<serde_json::Value>(client, "PATCH", &path, Some(&body), 30, "session")
        .map(|_| ())
        .map_err(|e| e.message)
}

fn fixture_session_permission(dir: &Path, session_id: &str) -> SessionPermissionInfo {
    let per_session = dir.join(format!("session_{session_id}.json"));
    if let Ok(text) = std::fs::read_to_string(per_session)
        && let Ok(info) = serde_json::from_str::<SessionPermissionInfo>(&text)
    {
        return info;
    }
    #[derive(Deserialize)]
    struct Row {
        id: String,
        #[serde(flatten)]
        info: SessionPermissionInfo,
    }
    if let Ok(text) = std::fs::read_to_string(dir.join("sessions.json"))
        && let Ok(rows) = serde_json::from_str::<Vec<Row>>(&text)
        && let Some(found) = rows.into_iter().find(|r| r.id == session_id)
    {
        return found.info;
    }
    SessionPermissionInfo::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_codex_model_matches_codex_prefixes_case_insensitively() {
        assert!(is_codex_model("codex/gpt-5.4"));
        assert!(is_codex_model("codex-cli/x"));
        assert!(is_codex_model("Codex/X"));
        assert!(is_codex_model("CODEX-CLI/x#high"));
        assert!(is_codex_model("codex/x#medium"));

        assert!(!is_codex_model("openai/gpt-5.4"));
        assert!(!is_codex_model("anthropic/claude-sonnet-4"));
        assert!(!is_codex_model("codex"));
        assert!(!is_codex_model(""));
    }

    #[test]
    fn draft_permission_modes_hides_ask_for_codex_unless_already_picked() {
        assert_eq!(
            draft_permission_modes(Some("codex/gpt-5.4"), None),
            &CODEX_PERMISSION_MODES
        );
        assert_eq!(
            draft_permission_modes(Some("codex/gpt-5.4"), Some(PermissionMode::AcceptEdits)),
            &CODEX_PERMISSION_MODES
        );
        assert_eq!(
            draft_permission_modes(Some("codex/gpt-5.4"), Some(PermissionMode::Ask)),
            &ALL_PERMISSION_MODES
        );
        assert_eq!(
            draft_permission_modes(Some("openai/gpt-5.4"), None),
            &ALL_PERMISSION_MODES
        );
        assert_eq!(draft_permission_modes(None, None), &ALL_PERMISSION_MODES);
    }
}
