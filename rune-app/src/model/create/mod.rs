//! What "new session", "new workspace" and "new project" send, and the rules around it
//! (`frontend/src/session/{draftSession,createDraftSession,newSession}.ts`, `lib/paths.ts`).

pub mod api;
pub mod paths;

use super::picker::base_id;
use super::types::Model;

/// Title the daemon replaces with a generated one after the first message.
pub const PLACEHOLDER_TITLE: &str = "Interactive Session";
pub const DEFAULT_AGENT: &str = "Code";

/// Where a session that does not exist yet will be created. `workspace_id` is `None` while the
/// project has no workspace in the menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
}

/// Starts the key of an unsent first message among the saved drafts. No session id starts so.
pub const DRAFT_KEY_PREFIX: &str = "new:";

impl Target {
    /// One draft per workspace, or per project without one (`draftComposerKey`).
    pub fn key(&self) -> String {
        let id = self.workspace_id.as_deref().or(self.project_id.as_deref());
        format!("{DRAFT_KEY_PREFIX}{}", id.unwrap_or("none"))
    }
}

/// The last model picked on this server, else the catalog's active one, else its first
/// (`pickDefaultModel` without a session).
pub fn pick_default_model(last: Option<&str>, models: &[Model]) -> Option<String> {
    let available = |id: &str| {
        models.is_empty()
            || models.iter().any(|m| m.id == id)
            || models.iter().any(|m| base_id(&m.id) == base_id(id))
    };
    last.filter(|id| !id.is_empty() && available(id))
        .map(str::to_owned)
        .or_else(|| {
            models
                .iter()
                .find(|m| m.is_default)
                .or_else(|| models.first())
                .map(|m| m.id.clone())
        })
}
