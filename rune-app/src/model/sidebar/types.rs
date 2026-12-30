//! The daemon's JSON behind the projects sidebar: projects, workspaces and shared UI state.
//! Sessions and bots reuse [`crate::model::overview::types::Session`] and
//! [`crate::model::types::Bot`]. Unknown fields are ignored and missing or `null` ones default.

use serde::{Deserialize, Deserializer, Serialize};

fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

fn default_true() -> bool {
    true
}

fn nullable_true<'de, D>(de: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(de)?.unwrap_or(true))
}

/// One entry of `GET /api/projects`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Project {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub created_at: String,
    pub parent_project_id: Option<String>,
    pub sort_order: Option<i64>,
    pub hidden_at: Option<String>,
    pub is_git: Option<bool>,
}

/// Live git summary on a [`Workspace`].
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct WorkspaceGitSummary {
    pub branch: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub ahead: u32,
    #[serde(deserialize_with = "nullable")]
    pub behind: u32,
    #[serde(deserialize_with = "nullable")]
    pub dirty_files: u32,
    #[serde(deserialize_with = "nullable")]
    pub insertions: u32,
    #[serde(deserialize_with = "nullable")]
    pub deletions: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    #[default]
    Primary,
    Managed,
    External,
    #[serde(other)]
    Other,
}

/// One entry of `GET /api/projects/{id}/workspaces`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Workspace {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub project_id: String,
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub kind: WorkspaceKind,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    pub display_name: Option<String>,
    pub base_ref: Option<String>,
    pub parent_workspace_id: Option<String>,
    pub created_by_session_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub note: String,
    #[serde(deserialize_with = "nullable")]
    pub setup_state: String,
    pub pinned_at: Option<String>,
    pub archived_at: Option<String>,
    pub sort_order: Option<i64>,
    #[serde(deserialize_with = "nullable")]
    pub last_activity_at: String,
    #[serde(deserialize_with = "nullable")]
    pub created_at: String,
    pub git: Option<WorkspaceGitSummary>,
}

impl Workspace {
    pub fn title(&self) -> &str {
        self.display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
    }
}

/// A pinned tab entry from `GET /api/ui-state`.
#[derive(Clone, Debug, Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(default)]
pub struct PinnedTabItem {
    pub id: String,
    pub kind: Option<String>,
    #[serde(rename = "ref")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl PinnedTabItem {
    pub fn kind_str(&self) -> &str {
        self.kind.as_deref().unwrap_or("")
    }

    pub fn target_str(&self) -> &str {
        self.target.as_deref().unwrap_or("")
    }
}

/// Sidebar preferences inside `GET /api/ui-state`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct SidebarPrefs {
    pub view: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub group_by: String,
    #[serde(deserialize_with = "nullable")]
    pub sort: String,
    #[serde(deserialize_with = "nullable")]
    pub filter: String,
    #[serde(deserialize_with = "nullable")]
    pub show_archived: bool,
    #[serde(deserialize_with = "nullable")]
    pub show_external_worktrees: bool,
    #[serde(default = "default_true", deserialize_with = "nullable_true")]
    pub show_empty_primary: bool,
    #[serde(default = "default_true", deserialize_with = "nullable_true")]
    pub show_models: bool,
    #[serde(deserialize_with = "nullable")]
    pub host_filter: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub collapsed: Vec<String>,
}

impl Default for SidebarPrefs {
    fn default() -> Self {
        Self {
            view: None,
            group_by: "project".to_owned(),
            sort: "manual".to_owned(),
            filter: "all".to_owned(),
            show_archived: false,
            show_external_worktrees: false,
            show_empty_primary: true,
            show_models: true,
            host_filter: Vec::new(),
            collapsed: Vec::new(),
        }
    }
}

fn default_sidebar_width() -> f32 {
    336.0
}

fn nullable_sidebar_width<'de, D>(de: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<f32>::deserialize(de)?.unwrap_or_else(default_sidebar_width))
}

fn default_right_panel_tab() -> String {
    "changes".to_owned()
}

fn nullable_right_panel_tab<'de, D>(de: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(de)?.unwrap_or_else(default_right_panel_tab))
}

fn default_right_panel_width() -> f32 {
    420.0
}

fn nullable_right_panel_width<'de, D>(de: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<f32>::deserialize(de)?.unwrap_or_else(default_right_panel_width))
}

/// Panel preferences inside `GET /api/ui-state`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct PanelPrefs {
    #[serde(default = "default_true", deserialize_with = "nullable_true")]
    pub sidebar_open: bool,
    #[serde(
        default = "default_sidebar_width",
        deserialize_with = "nullable_sidebar_width"
    )]
    pub sidebar_width: f32,
    #[serde(deserialize_with = "nullable")]
    pub right_panel_open: bool,
    #[serde(
        default = "default_right_panel_tab",
        deserialize_with = "nullable_right_panel_tab"
    )]
    pub right_panel_tab: String,
    #[serde(
        default = "default_right_panel_width",
        deserialize_with = "nullable_right_panel_width"
    )]
    pub right_panel_width: f32,
    #[serde(default = "default_true", deserialize_with = "nullable_true")]
    pub status_bar_visible: bool,
    #[serde(deserialize_with = "nullable")]
    pub status_bar_hidden: Vec<String>,
}

impl Default for PanelPrefs {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            sidebar_width: default_sidebar_width(),
            right_panel_open: false,
            right_panel_tab: default_right_panel_tab(),
            right_panel_width: default_right_panel_width(),
            status_bar_visible: true,
            status_bar_hidden: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UsageMode {
    #[default]
    Used,
    Left,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum UsageProviderId {
    Claude,
    Codex,
    Antigravity,
    #[serde(rename = "opencode-go")]
    OpenCodeGo,
}

impl UsageProviderId {
    pub const ALL: [Self; 4] = [
        Self::Claude,
        Self::Codex,
        Self::Antigravity,
        Self::OpenCodeGo,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::OpenCodeGo => "opencode-go",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::OpenCodeGo => "OpenCode Go",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "antigravity" => Some(Self::Antigravity),
            "opencode-go" => Some(Self::OpenCodeGo),
            _ => None,
        }
    }
}

fn default_usage_order() -> Vec<String> {
    UsageProviderId::ALL
        .iter()
        .map(|id| id.as_str().to_owned())
        .collect()
}

fn nullable_usage_order<'de, D>(de: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Vec<String>>::deserialize(de)?.unwrap_or_else(default_usage_order))
}

/// Usage panel preferences inside `GET /api/ui-state`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct UsagePrefs {
    #[serde(deserialize_with = "nullable")]
    pub mode: UsageMode,
    #[serde(deserialize_with = "nullable")]
    pub hidden: Vec<String>,
    #[serde(
        default = "default_usage_order",
        deserialize_with = "nullable_usage_order"
    )]
    pub order: Vec<String>,
}

impl Default for UsagePrefs {
    fn default() -> Self {
        Self {
            mode: UsageMode::Used,
            hidden: Vec::new(),
            order: default_usage_order(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiPrefs {
    #[serde(deserialize_with = "nullable")]
    pub sidebar: SidebarPrefs,
    #[serde(deserialize_with = "nullable")]
    pub panels: PanelPrefs,
    #[serde(deserialize_with = "nullable")]
    pub usage: UsagePrefs,
}

/// `GET /api/ui-state`. Read-only; the native app never writes UI state yet.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiState {
    #[serde(deserialize_with = "nullable")]
    pub revision: u64,
    #[serde(deserialize_with = "nullable")]
    pub prefs: UiPrefs,
    pub active_workspace_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub pinned_tabs: Vec<PinnedTabItem>,
    #[serde(deserialize_with = "nullable")]
    pub bot_order: Vec<String>,
}
