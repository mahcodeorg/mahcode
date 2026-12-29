use super::memory::{
    GROUP_PREVIEW_COUNT, MemoriesFilterState, MemoryKind, MemoryRecord, MemoryScope, MemoryStatus,
    MemoryStatusFilter, ReflectionRunRecord, ReflectionRunStatus, ReflectionSettings,
    build_memories_query, group_memories, has_running_reflection, is_settings_dirty,
    run_now_disabled_reason, visible_memories,
};
use crate::model::sidebar::types::Project;

fn mem(
    id: &str,
    scope: MemoryScope,
    project_id: Option<&str>,
    status: MemoryStatus,
    last_confirmed_at: &str,
) -> MemoryRecord {
    MemoryRecord {
        id: id.into(),
        scope,
        project_id: project_id.map(str::to_owned),
        kind: MemoryKind::UserPreference,
        content: format!("Memory {id}"),
        status,
        last_confirmed_at: last_confirmed_at.into(),
        ..Default::default()
    }
}

fn project(id: &str, name: &str) -> Project {
    Project {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    }
}

#[test]
fn group_memories_puts_global_first_and_sorts_projects_and_pinned() {
    let projects = vec![project("p2", "Zeta"), project("p1", "Alpha")];
    let memories = vec![
        mem(
            "g1",
            MemoryScope::Global,
            None,
            MemoryStatus::Active,
            "2026-01-02T00:00:00Z",
        ),
        mem(
            "g2",
            MemoryScope::Global,
            None,
            MemoryStatus::Pinned,
            "2026-01-01T00:00:00Z",
        ),
        mem(
            "z1",
            MemoryScope::Project,
            Some("p2"),
            MemoryStatus::Active,
            "2026-01-01T00:00:00Z",
        ),
        mem(
            "a1",
            MemoryScope::Project,
            Some("p1"),
            MemoryStatus::Active,
            "2026-01-03T00:00:00Z",
        ),
        mem(
            "u1",
            MemoryScope::Project,
            Some("unknown-id"),
            MemoryStatus::Active,
            "2026-01-01T00:00:00Z",
        ),
    ];
    let groups = group_memories(&memories, &projects);
    let keys: Vec<&str> = groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["global", "project:p1", "project:p2", "project:unknown-id"]
    );
    assert_eq!(groups[0].label, "Global");
    assert_eq!(groups[1].label, "Alpha");
    assert_eq!(groups[2].label, "Zeta");
    assert_eq!(groups[3].label, "unknown-id");
    // Pinned comes first in Global despite older timestamp.
    assert_eq!(groups[0].memories[0].id, "g2");
    assert_eq!(groups[0].memories[1].id, "g1");
}

#[test]
fn visible_memories_caps_at_preview_count_until_expanded() {
    let memories: Vec<MemoryRecord> = (0..12)
        .map(|i| {
            mem(
                &format!("m{i}"),
                MemoryScope::Global,
                None,
                MemoryStatus::Active,
                "2026-01-01T00:00:00Z",
            )
        })
        .collect();
    let groups = group_memories(&memories, &[]);
    assert_eq!(
        visible_memories(&groups[0], false).len(),
        GROUP_PREVIEW_COUNT
    );
    assert_eq!(visible_memories(&groups[0], true).len(), 12);
}

#[test]
fn build_memories_query_omits_defaults_and_trims_q() {
    let mut f = MemoriesFilterState::default();
    let q = build_memories_query(&f, 500);
    assert_eq!(q.scope, None);
    assert_eq!(q.project_id, None);
    assert_eq!(q.status.as_deref(), Some("active,pinned"));
    assert_eq!(q.kind, None);
    assert_eq!(q.q, None);

    f.scope = Some(MemoryScope::Project);
    f.project_id = "p1".into();
    f.kind = Some(MemoryKind::Workflow);
    f.status = MemoryStatusFilter::All;
    f.q = "  clippy  ".into();
    let q2 = build_memories_query(&f, 500);
    assert_eq!(q2.scope, Some(MemoryScope::Project));
    assert_eq!(q2.project_id.as_deref(), Some("p1"));
    assert_eq!(q2.status, None);
    assert_eq!(q2.kind, Some(MemoryKind::Workflow));
    assert_eq!(q2.q.as_deref(), Some("clippy"));
}

#[test]
fn settings_dirty_and_run_now_disabled_reason_match_web() {
    let saved = ReflectionSettings::default();
    let mut draft = saved.clone();
    assert!(!is_settings_dirty(&saved, &draft));
    assert_eq!(
        run_now_disabled_reason(&draft, &saved, false),
        Some("Select a reflection model first")
    );

    draft.model = Some("anthropic/claude-sonnet-4-6".into());
    assert!(is_settings_dirty(&saved, &draft));
    assert_eq!(
        run_now_disabled_reason(&draft, &saved, false),
        Some("Save settings to use the newly selected model")
    );

    let saved_with_model = draft.clone();
    assert_eq!(
        run_now_disabled_reason(&draft, &saved_with_model, false),
        None
    );
    assert_eq!(
        run_now_disabled_reason(&draft, &saved_with_model, true),
        Some("Reflection run is already in progress")
    );
    assert!(has_running_reflection(&[ReflectionRunRecord {
        status: ReflectionRunStatus::Running,
        ..Default::default()
    }]));
}
