use mahcode_core::SessionId;

use crate::db::Database;
use crate::db_memories::{
    MemoryEvidence, MemoryFilter, MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory,
};
use crate::reflection::extract::MemoryCandidate;
use crate::reflection::merge::{MergeOp, SessionCandidate, apply_merge_ops, parse_merge_ops};

fn cand(kind: MemoryKind, content: &str, evidence: &str) -> SessionCandidate {
    SessionCandidate {
        session_id: SessionId::new(),
        candidate: MemoryCandidate {
            scope: MemoryScope::Global,
            kind,
            content: content.into(),
            confidence: 0.8,
            evidence: evidence.into(),
        },
    }
}

#[test]
fn parse_merge_ops_handles_fences_and_ignores_invalid() {
    let raw = r#"```json
    {"ops":[
      {"op":"add","candidate":0,"content":"Use rustfmt"},
      {"op":"confirm","id":"m1","candidate":1},
      {"op":"update","id":"m2","content":"Updated","candidate":2},
      {"op":"supersede","id":"m3","candidate":3,"content":"Replaced"},
      {"op":"drop","candidate":4},
      {"op":"unknown","candidate":5},
      {"op":"add","candidate":6,"content":""}
    ]}
    ```"#;
    let ops = parse_merge_ops(raw);
    assert_eq!(ops.len(), 5);
    assert!(matches!(ops[0], MergeOp::Add { candidate: 0, .. }));
    assert!(matches!(ops[1], MergeOp::Confirm { candidate: 1, .. }));
    assert!(matches!(ops[2], MergeOp::Update { candidate: 2, .. }));
    assert!(matches!(ops[3], MergeOp::Supersede { candidate: 3, .. }));
    assert!(matches!(ops[4], MergeOp::Drop { candidate: 4 }));
}

#[test]
fn apply_merge_ops_enforces_pinned_and_rejected_protection() {
    let db = Database::open_in_memory().unwrap();

    let active_upd = db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::Workflow,
            content: "old workflow".into(),
            evidence_json: "[]".into(),
            confidence: 0.6,
            status: MemoryStatus::Active,
            source: MemorySource::Reflection,
        })
        .unwrap();
    let active_sup = db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::Tooling,
            content: "uses npm".into(),
            evidence_json: "[]".into(),
            confidence: 0.7,
            status: MemoryStatus::Active,
            source: MemorySource::Reflection,
        })
        .unwrap();
    let pinned = db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::CodingStyle,
            content: "keep pinned text".into(),
            evidence_json: "[]".into(),
            confidence: 0.9,
            status: MemoryStatus::Pinned,
            source: MemorySource::User,
        })
        .unwrap();
    let rejected = db
        .insert_memory(NewMemory {
            scope: MemoryScope::Global,
            project_id: None,
            kind: MemoryKind::Other,
            content: "never relearn this".into(),
            evidence_json: "[]".into(),
            confidence: 0.5,
            status: MemoryStatus::Rejected,
            source: MemorySource::Reflection,
        })
        .unwrap();

    let existing = vec![
        active_upd.clone(),
        active_sup.clone(),
        pinned.clone(),
        rejected.clone(),
    ];
    let cands = vec![
        cand(MemoryKind::UserPreference, "brand new fact", "ev0"),
        cand(MemoryKind::Workflow, "refined workflow", "ev1"),
        cand(MemoryKind::Tooling, "uses pnpm instead", "ev2"),
        cand(MemoryKind::CodingStyle, "try to overwrite pinned", "ev3"),
        cand(MemoryKind::Other, "try to revive rejected", "ev4"),
    ];
    let ops = vec![
        MergeOp::Add {
            candidate: 0,
            content: "brand new fact".into(),
        },
        MergeOp::Update {
            id: active_upd.id.clone(),
            content: "refined workflow".into(),
            candidate: 1,
        },
        MergeOp::Supersede {
            id: active_sup.id.clone(),
            candidate: 2,
            content: "uses pnpm instead".into(),
        },
        // Attempt illegal edits on pinned & rejected
        MergeOp::Update {
            id: pinned.id.clone(),
            content: "hacked pinned".into(),
            candidate: 3,
        },
        MergeOp::Supersede {
            id: pinned.id.clone(),
            candidate: 3,
            content: "replaced pinned".into(),
        },
        MergeOp::Confirm {
            id: rejected.id.clone(),
            candidate: 4,
        },
        MergeOp::Supersede {
            id: rejected.id.clone(),
            candidate: 4,
            content: "replaced rejected".into(),
        },
    ];

    let stats =
        apply_merge_ops(&db, MemoryScope::Global, None, &existing, &cands, &ops).unwrap();
    assert_eq!(stats.added, 1);
    assert_eq!(stats.updated, 2); // active_upd + pinned confirm
    assert_eq!(stats.superseded, 1); // active_sup only

    let upd_after = db.get_memory(&active_upd.id).unwrap().unwrap();
    assert_eq!(upd_after.content, "refined workflow");
    assert_eq!(upd_after.confirm_count, 2);
    let ev: Vec<MemoryEvidence> = serde_json::from_str(&upd_after.evidence_json).unwrap();
    assert_eq!(ev.len(), 1);

    let sup_after = db.get_memory(&active_sup.id).unwrap().unwrap();
    assert_eq!(sup_after.status, MemoryStatus::Superseded);
    assert!(sup_after.superseded_by.is_some());

    // Pinned content and status must be untouched
    let pinned_after = db.get_memory(&pinned.id).unwrap().unwrap();
    assert_eq!(pinned_after.content, "keep pinned text");
    assert_eq!(pinned_after.status, MemoryStatus::Pinned);
    assert_eq!(pinned_after.confirm_count, 2);

    // Rejected must remain untouched
    let rejected_after = db.get_memory(&rejected.id).unwrap().unwrap();
    assert_eq!(rejected_after.status, MemoryStatus::Rejected);
    assert_eq!(rejected_after.confirm_count, 1);

    let all_active = db
        .list_memories(&MemoryFilter {
            statuses: vec![MemoryStatus::Active],
            limit: 20,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(all_active.len(), 3); // brand new, refined, pnpm
}
