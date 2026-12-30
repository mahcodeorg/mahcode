//! 1:1 port of `frontend/src/layout/model.test.ts` and `frontend/src/workspace/layoutOps.test.ts`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use mahcode_app::model::layout::ops::{
    ClosedTab, NewIds, close_focused_op, close_session_op, closed_tab_of, cycle_group_op,
    cycle_tab_op, focused_session_id, focused_tab_kind, has_tab_shell, open_session_op,
    open_terminal_op, open_view_tab_op, replace_preview_session_op, split_focused_op, split_tab_op,
    tab_count,
};
use mahcode_app::model::layout::{
    BranchStep, LayoutNode, MAX_GROUPS, MAX_RATIO, MIN_RATIO, OpenTabInput, SplitDir, SplitOpts,
    TabKind, WorkspaceLayout, activate_tab, close_tab, create_default_session_layout,
    create_empty_layout, find_tab_by_ref, list_leaf_groups, move_tab, open_tab, set_split_ratio,
    split_group, top_corner_groups,
};

fn base() -> WorkspaceLayout {
    create_default_session_layout("s1", "t1", "g1", 1_000)
}

fn next_ids() -> NewIds {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
    NewIds::new(format!("t-new{n}"), format!("g-new{n}"))
}

#[test]
fn opens_deduplicates_activates_and_closes_tabs_using_mru_order() {
    let mut layout = create_default_session_layout("s1", "t1", "g1", 1_000);
    layout = open_tab(layout, OpenTabInput::session("t2", "s2"), None, 1_001);
    layout = open_tab(
        layout,
        OpenTabInput {
            id: "t3".into(),
            kind: TabKind::Diff,
            ref_id: "src/a.ts".into(),
            title: None,
            pinned: None,
            created_at: None,
        },
        None,
        1_002,
    );

    // Re-opening same (kind, ref) activates existing tab instead of duplicating.
    layout = open_tab(layout, OpenTabInput::session("t-dup", "s1"), None, 1_003);
    assert_eq!(layout.tabs.len(), 3);
    assert_eq!(layout.groups["g1"].active_tab_id.as_deref(), Some("t1"));

    // Closing t1 falls back to MRU (t3).
    layout = close_tab(layout, "t1");
    assert_eq!(layout.groups["g1"].active_tab_id.as_deref(), Some("t3"));
    assert_eq!(layout.groups["g1"].tab_ids, vec!["t2", "t3"]);

    layout = activate_tab(layout, "g1", "t2");
    assert_eq!(layout.groups["g1"].mru, vec!["t2", "t3"]);
}

#[test]
fn splits_groups_moves_tabs_across_groups_clamps_ratios_and_collapses_empty_groups() {
    let mut layout = create_default_session_layout("s1", "t1", "g1", 1_000);
    layout = open_tab(layout, OpenTabInput::session("t2", "s2"), Some("g1"), 1_001);
    layout = split_group(
        layout,
        "g1",
        "g2",
        SplitDir::Row,
        SplitOpts {
            ratio: Some(0.6),
            place_before: false,
        },
    );
    assert_eq!(list_leaf_groups(&layout.root), vec!["g1", "g2"]);
    assert_eq!(layout.active_group_id, "g2");

    layout = set_split_ratio(layout, &[], 0.99);
    match &layout.root {
        LayoutNode::Split { ratio, .. } => assert!((*ratio - MAX_RATIO).abs() < f64::EPSILON),
        _ => panic!("expected split"),
    }
    layout = set_split_ratio(layout, &[], 0.01);
    match &layout.root {
        LayoutNode::Split { ratio, .. } => assert!((*ratio - MIN_RATIO).abs() < f64::EPSILON),
        _ => panic!("expected split"),
    }

    layout = move_tab(layout, "t2", "g2", None);
    assert_eq!(layout.groups["g1"].tab_ids, vec!["t1"]);
    assert_eq!(layout.groups["g2"].tab_ids, vec!["t2"]);

    // Closing last tab in g2 collapses g2 back to single leaf g1.
    layout = close_tab(layout, "t2");
    assert_eq!(
        layout.groups.keys().cloned().collect::<Vec<_>>(),
        vec!["g1"]
    );
    assert_eq!(
        layout.root,
        LayoutNode::Leaf {
            group_id: "g1".into(),
            extra: Default::default(),
        }
    );
    assert_eq!(layout.active_group_id, "g1");
}

#[test]
fn reorders_tabs_within_the_same_group() {
    let mut layout = create_default_session_layout("s1", "t1", "g1", 1_000);
    layout = open_tab(layout, OpenTabInput::session("t2", "s2"), None, 1_001);
    layout = open_tab(layout, OpenTabInput::session("t3", "s3"), None, 1_002);
    layout = move_tab(layout, "t3", "g1", Some(0));
    assert_eq!(layout.groups["g1"].tab_ids, vec!["t3", "t1", "t2"]);
}

#[test]
fn top_corner_groups_picks_leaf_and_nested_splits() {
    let leaf = LayoutNode::Leaf {
        group_id: "g1".into(),
        extra: Default::default(),
    };
    assert_eq!(top_corner_groups(&leaf), ("g1", "g1"));

    let nested = LayoutNode::Split {
        dir: SplitDir::Row,
        ratio: 0.5,
        a: Box::new(LayoutNode::Leaf {
            group_id: "left".into(),
            extra: Default::default(),
        }),
        b: Box::new(LayoutNode::Split {
            dir: SplitDir::Column,
            ratio: 0.5,
            a: Box::new(LayoutNode::Leaf {
                group_id: "top-right".into(),
                extra: Default::default(),
            }),
            b: Box::new(LayoutNode::Leaf {
                group_id: "bottom-right".into(),
                extra: Default::default(),
            }),
            extra: Default::default(),
        }),
        extra: Default::default(),
    };
    assert_eq!(top_corner_groups(&nested), ("left", "top-right"));
}

#[test]
fn enforces_group_limits_and_nested_ratio_path() {
    let mut layout = create_empty_layout("g0");
    for i in 1..MAX_GROUPS + 4 {
        let target = format!("g{}", i - 1);
        let new_gid = format!("g{i}");
        layout = split_group(
            layout,
            &target,
            &new_gid,
            SplitDir::Row,
            SplitOpts::default(),
        );
    }
    assert_eq!(layout.groups.len(), MAX_GROUPS);

    let nested = split_group(
        split_group(
            create_default_session_layout("s1", "t1", "g1", 1_000),
            "g1",
            "g2",
            SplitDir::Row,
            SplitOpts::default(),
        ),
        "g2",
        "g3",
        SplitDir::Column,
        SplitOpts::default(),
    );
    let updated = set_split_ratio(nested, &[BranchStep::B], 0.75);
    match &updated.root {
        LayoutNode::Split { b, .. } => match b.as_ref() {
            LayoutNode::Split { ratio, .. } => assert!((*ratio - 0.75).abs() < f64::EPSILON),
            _ => panic!("expected nested split"),
        },
        _ => panic!("expected root split"),
    }
}

#[test]
fn layout_ops_focus_open_split_close_and_cycle() {
    let two = open_session_op(base(), "s2", next_ids(), false, None, 1_001);
    let again = open_session_op(two, "s1", next_ids(), false, None, 1_002);
    assert_eq!(again.tabs.len(), 2);
    assert_eq!(focused_session_id(Some(&again)), Some("s1"));

    let next = open_session_op(base(), "s2", next_ids(), false, None, 1_001);
    assert_eq!(next.groups["g1"].tab_ids.len(), 2);
    assert_eq!(focused_session_id(Some(&next)), Some("s2"));

    let split = open_session_op(base(), "s2", next_ids(), true, None, 1_001);
    assert_eq!(list_leaf_groups(&split.root).len(), 2);
    assert!(matches!(
        split.root,
        LayoutNode::Split {
            dir: SplitDir::Row,
            ..
        }
    ));
    assert_eq!(focused_session_id(Some(&split)), Some("s2"));
    assert_eq!(
        find_tab_by_ref(&split, &TabKind::Session, "s1").map(|(_, g)| g),
        Some("g1")
    );

    let empty_split = split_focused_op(base(), SplitDir::Column, "g2");
    assert_eq!(empty_split.active_group_id, "g2");
    assert_eq!(focused_session_id(Some(&empty_split)), None);
    let closed = close_focused_op(empty_split);
    assert_eq!(list_leaf_groups(&closed.root), vec!["g1"]);
    assert!(close_focused_op(closed).groups["g1"].tab_ids.is_empty());

    let single = base();
    assert_eq!(
        split_tab_op(single.clone(), "t1", SplitDir::Row, "g2"),
        single
    );
    let two = open_session_op(base(), "s2", NewIds::new("t2", "x"), false, None, 1_001);
    let out = split_tab_op(two, "t2", SplitDir::Row, "g2");
    assert_eq!(out.groups["g2"].tab_ids, vec!["t2"]);
    assert_eq!(out.groups["g1"].tab_ids, vec!["t1"]);

    let two = open_session_op(base(), "s2", NewIds::new("t2", "x"), false, None, 1_001);
    assert_eq!(
        focused_session_id(Some(&close_focused_op(two.clone()))),
        Some("s1")
    );
    let gone = close_session_op(two.clone(), "s1");
    assert_eq!(
        gone.tabs
            .values()
            .map(|t| t.ref_id.as_str())
            .collect::<Vec<_>>(),
        vec!["s2"]
    );
    assert_eq!(
        closed_tab_of(&two, "t2"),
        Some(ClosedTab {
            kind: TabKind::Session,
            ref_id: "s2".into(),
        })
    );

    let split_cycle = open_session_op(base(), "s2", NewIds::new("t2", "g2"), true, None, 1_001);
    assert_eq!(
        cycle_group_op(split_cycle.clone(), -1).active_group_id,
        "g1"
    );
    assert_eq!(cycle_group_op(split_cycle, 1).active_group_id, "g1");
    let two_cycle = open_session_op(base(), "s2", NewIds::new("t2", "x"), false, None, 1_001);
    assert_eq!(
        focused_session_id(Some(&cycle_tab_op(two_cycle, 1))),
        Some("s1")
    );
}

#[test]
fn replace_preview_session_replaces_in_place_and_never_overwrites_pinned() {
    let s1 = base();
    let s2 = replace_preview_session_op(s1, "s2", next_ids(), false, None, None, 1_001);
    assert_eq!(s2.groups["g1"].tab_ids.len(), 1);
    assert_eq!(focused_session_id(Some(&s2)), Some("s2"));

    let s3 = replace_preview_session_op(s2, "s3", next_ids(), false, None, None, 1_002);
    assert_eq!(s3.groups["g1"].tab_ids.len(), 1);
    assert_eq!(focused_session_id(Some(&s3)), Some("s3"));

    let with_term = open_terminal_op(base(), "term-1", next_ids(), Some("Terminal"), None, 1_001);
    let replaced =
        replace_preview_session_op(with_term, "s2", next_ids(), false, None, None, 1_002);
    let gid = replaced.active_group_id.clone();
    assert_eq!(replaced.groups[&gid].tab_ids.len(), 2);
    assert!(find_tab_by_ref(&replaced, &TabKind::Terminal, "term-1").is_some());
    assert!(find_tab_by_ref(&replaced, &TabKind::Session, "s1").is_none());
    assert_eq!(focused_session_id(Some(&replaced)), Some("s2"));

    let split = replace_preview_session_op(base(), "s2", next_ids(), true, None, None, 1_001);
    assert_eq!(list_leaf_groups(&split.root).len(), 2);
    assert_eq!(focused_session_id(Some(&split)), Some("s2"));
    assert_eq!(
        find_tab_by_ref(&split, &TabKind::Session, "s1").map(|(_, g)| g),
        Some("g1")
    );

    let pinned: HashSet<String> = ["manager".to_owned()].into_iter().collect();
    let start = create_default_session_layout("manager", "t-mgr", "g1", 1_000);
    let with_child = replace_preview_session_op(
        start,
        "child-1",
        next_ids(),
        false,
        None,
        Some(&pinned),
        1_001,
    );
    assert_eq!(with_child.groups["g1"].tab_ids.len(), 2);
    assert!(find_tab_by_ref(&with_child, &TabKind::Session, "manager").is_some());
    assert_eq!(focused_session_id(Some(&with_child)), Some("child-1"));

    let with_child2 = replace_preview_session_op(
        with_child,
        "child-2",
        next_ids(),
        false,
        None,
        Some(&pinned),
        1_002,
    );
    assert_eq!(with_child2.groups["g1"].tab_ids.len(), 2);
    assert!(find_tab_by_ref(&with_child2, &TabKind::Session, "manager").is_some());
    assert!(find_tab_by_ref(&with_child2, &TabKind::Session, "child-1").is_none());
    assert_eq!(focused_session_id(Some(&with_child2)), Some("child-2"));

    let after_close = close_focused_op(with_child2);
    assert_eq!(tab_count(Some(&after_close)), 1);
    assert_eq!(
        after_close.groups["g1"].active_tab_id.as_deref(),
        Some("t-mgr")
    );
    assert_eq!(focused_session_id(Some(&after_close)), Some("manager"));
    assert!(has_tab_shell(Some(&after_close), pinned.len()));

    let empty = create_empty_layout("g1");
    assert!(!has_tab_shell(None, 0));
    assert!(!has_tab_shell(None, 1));
    assert!(!has_tab_shell(Some(&empty), 0));
    assert!(has_tab_shell(Some(&empty), 1));
}

#[test]
fn open_view_tab_and_open_terminal_reuse_existing() {
    let with_mem = open_view_tab_op(base(), TabKind::Memories, next_ids(), None, None, 1_001);
    assert_eq!(focused_tab_kind(Some(&with_mem)), Some(TabKind::Memories));
    assert_eq!(focused_session_id(Some(&with_mem)), None);
    let mem_tid = find_tab_by_ref(&with_mem, &TabKind::Memories, "memories")
        .map(|(tid, _)| tid.to_owned())
        .unwrap();
    assert_eq!(with_mem.tabs[&mem_tid].title.as_deref(), Some("Memories"));

    let with_auto = open_view_tab_op(
        with_mem,
        TabKind::Automations,
        next_ids(),
        None,
        None,
        1_002,
    );
    assert_eq!(
        focused_tab_kind(Some(&with_auto)),
        Some(TabKind::Automations)
    );
    assert_eq!(with_auto.tabs.len(), 3);

    let back_to_mem = open_view_tab_op(with_auto, TabKind::Memories, next_ids(), None, None, 1_003);
    assert_eq!(
        focused_tab_kind(Some(&back_to_mem)),
        Some(TabKind::Memories)
    );
    assert_eq!(back_to_mem.tabs.len(), 3);

    let term = open_terminal_op(base(), "term-1", next_ids(), Some("Terminal"), None, 1_001);
    let (term_tid, _) = find_tab_by_ref(&term, &TabKind::Terminal, "term-1").unwrap();
    let term_tid = term_tid.to_owned();
    assert_eq!(term.tabs[&term_tid].title.as_deref(), Some("Terminal"));
    let gid = term.active_group_id.clone();
    assert_eq!(
        term.groups[&gid].active_tab_id.as_deref(),
        Some(term_tid.as_str())
    );
    assert_eq!(term.groups[&gid].tab_ids.len(), 2);
    let again = open_terminal_op(term, "term-1", next_ids(), None, None, 1_002);
    assert_eq!(again.tabs.len(), 2);
}

#[test]
fn move_across_groups_to_index_close_inactive_and_preview_keeps_extra() {
    let mut layout = open_tab(base(), OpenTabInput::session("t2", "s2"), None, 1_001);
    layout = open_tab(layout, OpenTabInput::session("t3", "s3"), None, 1_002);
    layout = split_group(layout, "g1", "g2", SplitDir::Row, SplitOpts::default());
    layout = open_tab(layout, OpenTabInput::session("t4", "s4"), Some("g2"), 1_003);
    // Move t2 from g1 into g2 at index 0 (before t4).
    let moved = move_tab(layout, "t2", "g2", Some(0));
    assert_eq!(moved.groups["g2"].tab_ids, vec!["t2", "t4"]);
    assert_eq!(moved.groups["g1"].tab_ids, vec!["t1", "t3"]);
    assert_eq!(moved.active_group_id, "g2");

    // Closing an inactive tab in g1 leaves g1's active tab unchanged.
    let g1_active_before = moved.groups["g1"].active_tab_id.clone();
    assert_eq!(g1_active_before.as_deref(), Some("t3"));
    let closed_inactive = close_tab(moved, "t1");
    assert_eq!(
        closed_inactive.groups["g1"].active_tab_id.as_deref(),
        Some("t3")
    );
    assert_eq!(closed_inactive.groups["g1"].tab_ids, vec!["t3"]);

    // replace_preview_session_op keeps layout-level extra fields intact.
    let mut preview_layout = closed_inactive;
    preview_layout
        .extra
        .insert("futureFlag".into(), serde_json::Value::Bool(true));
    let replaced =
        replace_preview_session_op(preview_layout, "s5", next_ids(), false, None, None, 1_004);
    assert_eq!(
        replaced.extra.get("futureFlag"),
        Some(&serde_json::Value::Bool(true))
    );
    assert_eq!(focused_session_id(Some(&replaced)), Some("s5"));
}
