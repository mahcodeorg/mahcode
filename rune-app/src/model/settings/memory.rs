//! Pure data types, grouping, filtering, and validation for the Memories page,
//! matching `memoryTypes.ts`, `memoryGroups.ts`, and `memoryState.ts`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::sidebar::types::Project;

/// Runs fetched for the history list (server clamps at 200).
pub const RUNS_FETCH_LIMIT: u32 = 50;
/// Runs visible before "Show more".
pub const RUNS_PREVIEW_COUNT: usize = 5;
/// Number of rows shown in a collapsed-by-default group before "Show all".
pub const GROUP_PREVIEW_COUNT: usize = 8;
/// Default limit for `GET /api/memories`.
pub const MEMORIES_FETCH_LIMIT: u32 = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    #[default]
    Global,
    Project,
}

impl MemoryScope {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryScope::Global => "global",
            MemoryScope::Project => "project",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MemoryScope::Global => "Global",
            MemoryScope::Project => "Project",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "global" => Some(Self::Global),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    #[default]
    UserPreference,
    CodingStyle,
    ProjectFact,
    Workflow,
    Tooling,
    Correction,
    Other,
}

impl MemoryKind {
    pub const ALL: &'static [MemoryKind] = &[
        MemoryKind::UserPreference,
        MemoryKind::CodingStyle,
        MemoryKind::ProjectFact,
        MemoryKind::Workflow,
        MemoryKind::Tooling,
        MemoryKind::Correction,
        MemoryKind::Other,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MemoryKind::UserPreference => "user_preference",
            MemoryKind::CodingStyle => "coding_style",
            MemoryKind::ProjectFact => "project_fact",
            MemoryKind::Workflow => "workflow",
            MemoryKind::Tooling => "tooling",
            MemoryKind::Correction => "correction",
            MemoryKind::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MemoryKind::UserPreference => "User preference",
            MemoryKind::CodingStyle => "Coding style",
            MemoryKind::ProjectFact => "Project fact",
            MemoryKind::Workflow => "Workflow",
            MemoryKind::Tooling => "Tooling",
            MemoryKind::Correction => "Correction",
            MemoryKind::Other => "Other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.as_str() == s)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    #[default]
    Active,
    Superseded,
    Rejected,
    Pinned,
}

impl MemoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryStatus::Active => "active",
            MemoryStatus::Superseded => "superseded",
            MemoryStatus::Rejected => "rejected",
            MemoryStatus::Pinned => "pinned",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySource {
    #[default]
    Reflection,
    Agent,
    User,
}

impl MemorySource {
    pub fn label(self) -> &'static str {
        match self {
            MemorySource::Reflection => "reflection",
            MemorySource::Agent => "agent",
            MemorySource::User => "user",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionTrigger {
    #[default]
    Schedule,
    Manual,
}

impl ReflectionTrigger {
    pub fn label(self) -> &'static str {
        match self {
            ReflectionTrigger::Schedule => "schedule",
            ReflectionTrigger::Manual => "manual",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionRunStatus {
    #[default]
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ReflectionRunStatus {
    pub fn label(self) -> &'static str {
        match self {
            ReflectionRunStatus::Running => "running",
            ReflectionRunStatus::Succeeded => "succeeded",
            ReflectionRunStatus::Failed => "failed",
            ReflectionRunStatus::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionSettings {
    pub enabled: bool,
    pub model: Option<String>,
    /// `HH:MM` in local time.
    pub run_at: String,
    pub min_idle_minutes: u32,
    pub max_sessions_per_run: u32,
    pub expose_to_agents: bool,
}

impl Default for ReflectionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            model: None,
            run_at: "03:00".to_owned(),
            min_idle_minutes: 60,
            max_sessions_per_run: 50,
            expose_to_agents: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionRunRecord {
    pub id: String,
    pub trigger: ReflectionTrigger,
    pub model: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: ReflectionRunStatus,
    pub sessions_seen: u32,
    pub added: u32,
    pub updated: u32,
    pub superseded: u32,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryRecord {
    pub id: String,
    pub scope: MemoryScope,
    pub project_id: Option<String>,
    pub kind: MemoryKind,
    pub content: String,
    pub evidence_json: String,
    pub confidence: f64,
    pub confirm_count: u32,
    pub status: MemoryStatus,
    pub source: MemorySource,
    pub superseded_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_confirmed_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListMemoriesQuery {
    pub scope: Option<MemoryScope>,
    pub project_id: Option<String>,
    pub status: Option<String>,
    pub kind: Option<MemoryKind>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CreateMemoryInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<MemoryScope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<MemoryKind>,
    pub content: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateMemoryInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<MemoryKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<MemoryStatus>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemoryStatusFilter {
    #[default]
    ActivePinned,
    Active,
    Pinned,
    Superseded,
    Rejected,
    All,
}

impl MemoryStatusFilter {
    pub const ALL: &'static [MemoryStatusFilter] = &[
        MemoryStatusFilter::ActivePinned,
        MemoryStatusFilter::Active,
        MemoryStatusFilter::Pinned,
        MemoryStatusFilter::Superseded,
        MemoryStatusFilter::Rejected,
        MemoryStatusFilter::All,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MemoryStatusFilter::ActivePinned => "active,pinned",
            MemoryStatusFilter::Active => "active",
            MemoryStatusFilter::Pinned => "pinned",
            MemoryStatusFilter::Superseded => "superseded",
            MemoryStatusFilter::Rejected => "rejected",
            MemoryStatusFilter::All => "all",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MemoryStatusFilter::ActivePinned => "Active + Pinned",
            MemoryStatusFilter::Active => "Active",
            MemoryStatusFilter::Pinned => "Pinned",
            MemoryStatusFilter::Superseded => "Superseded",
            MemoryStatusFilter::Rejected => "Rejected",
            MemoryStatusFilter::All => "All statuses",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|f| f.as_str() == s)
    }

    pub fn includes_rejected(self) -> bool {
        matches!(self, MemoryStatusFilter::Rejected | MemoryStatusFilter::All)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoriesFilterState {
    pub scope: Option<MemoryScope>,
    pub project_id: String,
    pub kind: Option<MemoryKind>,
    pub status: MemoryStatusFilter,
    pub q: String,
}

pub fn build_memories_query(filter: &MemoriesFilterState, limit: u32) -> ListMemoriesQuery {
    let q = filter.q.trim();
    ListMemoriesQuery {
        scope: filter.scope,
        project_id: (filter.scope == Some(MemoryScope::Project) && !filter.project_id.is_empty())
            .then(|| filter.project_id.clone()),
        status: (filter.status != MemoryStatusFilter::All)
            .then(|| filter.status.as_str().to_owned()),
        kind: filter.kind,
        q: (!q.is_empty()).then(|| q.to_owned()),
        limit: Some(limit),
        offset: None,
    }
}

fn normalized_model(model: Option<&str>) -> Option<&str> {
    model.map(str::trim).filter(|m| !m.is_empty())
}

pub fn is_settings_dirty(saved: &ReflectionSettings, draft: &ReflectionSettings) -> bool {
    saved.enabled != draft.enabled
        || normalized_model(saved.model.as_deref()) != normalized_model(draft.model.as_deref())
        || saved.run_at != draft.run_at
        || saved.min_idle_minutes != draft.min_idle_minutes
        || saved.max_sessions_per_run != draft.max_sessions_per_run
        || saved.expose_to_agents != draft.expose_to_agents
}

pub fn run_now_disabled_reason(
    draft: &ReflectionSettings,
    saved: &ReflectionSettings,
    running: bool,
) -> Option<&'static str> {
    if running {
        return Some("Reflection run is already in progress");
    }
    if normalized_model(draft.model.as_deref()).is_none() {
        return Some("Select a reflection model first");
    }
    if normalized_model(saved.model.as_deref()) != normalized_model(draft.model.as_deref()) {
        return Some("Save settings to use the newly selected model");
    }
    None
}

pub fn has_running_reflection(runs: &[ReflectionRunRecord]) -> bool {
    runs.iter()
        .any(|r| r.status == ReflectionRunStatus::Running)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemoryGroup {
    /// `global` or `project:<id>`.
    pub key: String,
    pub label: String,
    pub project_id: Option<String>,
    pub memories: Vec<MemoryRecord>,
}

const GLOBAL_KEY: &str = "global";

fn status_rank(memory: &MemoryRecord) -> u8 {
    if memory.status == MemoryStatus::Pinned {
        0
    } else {
        1
    }
}

/// Pinned first, then most recently confirmed.
pub fn compare_memories(a: &MemoryRecord, b: &MemoryRecord) -> std::cmp::Ordering {
    status_rank(a)
        .cmp(&status_rank(b))
        .then_with(|| b.last_confirmed_at.cmp(&a.last_confirmed_at))
}

/// Group memories by scope: Global (user scope) first, then one group per
/// project sorted by name. Unknown project ids keep their id as the label.
pub fn group_memories(memories: &[MemoryRecord], projects: &[Project]) -> Vec<MemoryGroup> {
    let mut groups: BTreeMap<String, MemoryGroup> = BTreeMap::new();
    for memory in memories {
        let project_id = memory
            .project_id
            .as_deref()
            .filter(|id| memory.scope == MemoryScope::Project && !id.is_empty());
        let key = match project_id {
            Some(id) => format!("project:{id}"),
            None => GLOBAL_KEY.to_owned(),
        };
        let group = groups.entry(key.clone()).or_insert_with(|| {
            let label = match project_id {
                Some(id) => projects
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| id.to_owned()),
                None => "Global".to_owned(),
            };
            MemoryGroup {
                key,
                label,
                project_id: project_id.map(str::to_owned),
                memories: Vec::new(),
            }
        });
        group.memories.push(memory.clone());
    }
    let mut list: Vec<MemoryGroup> = groups.into_values().collect();
    for group in &mut list {
        group.memories.sort_by(compare_memories);
    }
    list.sort_by(|a, b| {
        if a.key == GLOBAL_KEY {
            std::cmp::Ordering::Less
        } else if b.key == GLOBAL_KEY {
            std::cmp::Ordering::Greater
        } else {
            a.label.cmp(&b.label)
        }
    });
    list
}

pub fn visible_memories(group: &MemoryGroup, expanded: bool) -> &[MemoryRecord] {
    if expanded || group.memories.len() <= GROUP_PREVIEW_COUNT {
        &group.memories
    } else {
        &group.memories[..GROUP_PREVIEW_COUNT]
    }
}

/// Applies `ListMemoriesQuery` in memory for `--fixtures` sources.
pub fn filter_fixture_memories(
    items: Vec<MemoryRecord>,
    query: &ListMemoriesQuery,
) -> Vec<MemoryRecord> {
    let q_lower = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let statuses: Option<Vec<&str>> = query
        .status
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "all")
        .map(|s| s.split(',').map(str::trim).collect());
    let mut out: Vec<MemoryRecord> = items
        .into_iter()
        .filter(|m| query.scope.is_none_or(|s| m.scope == s))
        .filter(|m| {
            query
                .project_id
                .as_deref()
                .is_none_or(|pid| m.project_id.as_deref() == Some(pid))
        })
        .filter(|m| query.kind.is_none_or(|k| m.kind == k))
        .filter(|m| {
            statuses
                .as_ref()
                .is_none_or(|list| list.contains(&m.status.as_str()))
        })
        .filter(|m| {
            q_lower
                .as_deref()
                .is_none_or(|q| m.content.to_lowercase().contains(q))
        })
        .collect();
    let offset = query.offset.unwrap_or(0) as usize;
    if offset >= out.len() {
        return Vec::new();
    }
    if offset > 0 {
        out.drain(..offset);
    }
    if let Some(limit) = query.limit {
        out.truncate(limit as usize);
    }
    out
}
