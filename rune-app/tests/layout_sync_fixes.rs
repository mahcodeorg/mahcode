//! Regression tests for L4a round 2 fixes (B1, B2, B3, M4, M10, S5, S6, S10-S13, Part C).

#[path = "frame_support/mod.rs"]
mod frame_support;

use std::sync::mpsc;

use frame_support::Harness;
use mahcode_app::model::layout::ops::{NewIds, open_session_op};
use mahcode_app::model::layout::sync::{LayoutSync, LayoutSyncOp, PutOutcome, SYNC_DEBOUNCE_SECS};
use mahcode_app::model::layout::{
    LayoutDocument, TabKind, create_default_session_layout, find_tab_by_ref,
};
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::settings::types::{
    Refusal, Reply as PrefReply, StampedReply, UiStateSaveOrigin,
};
use mahcode_app::model::sidebar::api::{Data as SidebarData, Want as SidebarWant};
use mahcode_app::model::sidebar::types::{PinnedTabItem, Project, Workspace};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{Reply, State};
use rune::{Key, KeyEvent, Mods};

const WIDE: (f32, f32) = (1280.0, 800.0);

fn mod_shift_t() -> KeyEvent {
    let mut mods = Mods::default();
    if cfg!(target_os = "macos") {
        mods.cmd = true;
    } else {
        mods.ctrl = true;
    }
    mods.shift = true;
    KeyEvent {
        key: Key::Text("t".into()),
        mods,
    }
}

/// B1a + B1b: edit while a PUT is in flight -> 409 -> second 409 / network error.
#[test]
fn b1_in_flight_edit_then_409_then_second_409_and_error_keeps_revision_and_draft() {
    let mut sync = LayoutSync::default();
    assert!(sync.ensure_workspace(Some("ws-1")).is_some());
    let l1 = create_default_session_layout("s1", "t1", "g1", 100);
    let _ = sync.apply_get_reply(
        "ws-1",
        sync.get_seq,
        Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 5,
            layout: Some(l1.clone()),
        }),
        None,
        100,
        1.0,
    );

    // Edit 1 -> flush at t = 1.5
    sync.record_op(
        LayoutSyncOp::OpenSession {
            session_id: "s2".into(),
            tab_id: "t2".into(),
            group_id: "g1".into(),
            split: false,
            target_group_id: None,
            now_ms: 200,
        },
        1.1,
    );
    let (_, seq1, req1) = sync.poll_flush(1.5, Some(&l1)).expect("first PUT");
    assert_eq!(req1.base_revision, 5);
    assert!(sync.in_flight_put.is_some());

    // Edit 2 while PUT 1 is in flight (debounce_due = 1.6 + 0.3 = 1.9).
    sync.record_op(
        LayoutSyncOp::OpenSession {
            session_id: "s3".into(),
            tab_id: "t3".into(),
            group_id: "g1".into(),
            split: false,
            target_group_id: None,
            now_ms: 300,
        },
        1.6,
    );

    // At t = 2.5 (past debounce_due 1.9), PUT 1 is still in flight.
    assert!(sync.poll_flush(2.5, Some(&l1)).is_none());

    // PUT 1 gets 409 with server revision = 8.
    let remote = create_default_session_layout("s-remote", "t-r", "g1", 250);
    let outcome = sync.apply_put_reply(
        "ws-1",
        seq1,
        Ok(Err(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 8,
            layout: Some(remote.clone()),
        })),
        2.5,
    );
    let seq2 = match outcome {
        PutOutcome::RetryConflict { seq, request, .. } => {
            assert_eq!(request.base_revision, 8);
            seq
        }
        other => panic!("expected RetryConflict, got {other:?}"),
    };
    assert_eq!(
        sync.revision, 8,
        "B1b: self.revision must update to server_doc.revision on 409"
    );

    // Retry PUT 2 gets a second 409 with revision = 10.
    let outcome2 = sync.apply_put_reply(
        "ws-1",
        seq2,
        Ok(Err(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 10,
            layout: Some(remote),
        })),
        3.0,
    );
    assert!(matches!(outcome2, PutOutcome::Failed));
    assert_eq!(sync.revision, 10);

    // Backoff flush must send base_revision == 10.
    let (_, seq3, req3) = sync
        .poll_flush(3.0 + SYNC_DEBOUNCE_SECS * 2.0 + 0.1, Some(&l1))
        .expect("backoff retry PUT");
    assert_eq!(req3.base_revision, 10);

    // And a network error on seq3 keeps revision 10 and re-queues for backoff.
    let outcome3 = sync.apply_put_reply("ws-1", seq3, Err("network down".into()), 4.0);
    assert!(matches!(outcome3, PutOutcome::Failed));
    assert_eq!(sync.revision, 10);
}

#[test]
fn b1a_state_poll_layout_sync_does_not_arm_past_wake_while_in_flight_and_keeps_draft() {
    let mut h = Harness::new("b1a_wake", WIDE);
    h.rt.state.layout_sync.ensure_workspace(Some("ws-1"));
    let l1 = create_default_session_layout("s1", "t1", "g1", 100);
    h.rt.state.layout = Some(l1.clone());
    let _ = h.rt.state.layout_sync.apply_get_reply(
        "ws-1",
        h.rt.state.layout_sync.get_seq,
        Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 1,
            layout: Some(l1),
        }),
        None,
        100,
        h.rt.clock(),
    );
    h.rt.state.draft = rune::TextEdit::new("unsent draft");

    let t0 = h.rt.clock();
    h.rt.state.layout_sync.record_op(
        LayoutSyncOp::OpenSession {
            session_id: "s2".into(),
            tab_id: "t2".into(),
            group_id: "g1".into(),
            split: false,
            target_group_id: None,
            now_ms: 200,
        },
        t0,
    );
    // Advance clock past debounce so PUT 1 goes in flight.
    h.rt.frame(0.5);
    let seq1 = h.rt.state.layout_sync.put_seq;
    assert!(h.rt.state.layout_sync.in_flight_put.is_some());

    // Edit while PUT 1 is in flight.
    let edit_clock = h.rt.clock();
    h.rt.state.layout_sync.record_op(
        LayoutSyncOp::OpenSession {
            session_id: "s3".into(),
            tab_id: "t3".into(),
            group_id: "g1".into(),
            split: false,
            target_group_id: None,
            now_ms: 300,
        },
        edit_clock,
    );
    // Advance past debounce_due while PUT 1 is STILL in flight.
    h.rt.frame(0.5);
    let now = h.rt.clock();
    if let Some(deadline) = h.rt.wake_deadline() {
        assert!(
            deadline > now,
            "B1a: wake_deadline ({deadline}) must not be in the past (now={now}) while PUT is in flight"
        );
    }

    // 409 then network error preserves draft and local layout.
    let remote = create_default_session_layout("s-remote", "t-r", "g1", 250);
    h.rt.state.apply(Reply::WorkspaceLayoutSaved {
        workspace_id: "ws-1".into(),
        seq: seq1,
        result: Ok(Err(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 3,
            layout: Some(remote),
        })),
    });
    let seq2 = h.rt.state.layout_sync.put_seq;
    h.rt.state.apply(Reply::WorkspaceLayoutSaved {
        workspace_id: "ws-1".into(),
        seq: seq2,
        result: Err("offline".into()),
    });
    assert_eq!(h.rt.state.draft.text, "unsent draft");
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));
}

/// B2: Failed `Request::BotOrder` after a pins 409 must clear `pinned_409_retry_pending`
/// and roll back `pinned_tabs` to `confirmed_pinned_tabs`, unless a newer local change is queued.
#[test]
fn b2_failed_bot_order_after_pin_409_clears_flag_and_rolls_back() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.sidebar.store.ui_state_loaded = true;
    let confirmed = vec![PinnedTabItem {
        id: "pin:session:s1".into(),
        kind: Some("session".into()),
        target: Some("s1".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    }];
    let local_pin = PinnedTabItem {
        id: "pin:session:s2".into(),
        kind: Some("session".into()),
        target: Some("s2".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    };
    state.tab_ui.confirmed_pinned_tabs = Some(confirmed.clone());
    state.sidebar.store.ui_state.pinned_tabs = vec![confirmed[0].clone(), local_pin.clone()];
    state.tab_ui.pinned_in_flight = true;

    state.apply_preferences(StampedReply {
        generation: 0,
        reply: PrefReply::UiStateSaved {
            origin: UiStateSaveOrigin::Tabs,
            result: Err(Refusal {
                status: 409,
                code: None,
                message: "conflict".into(),
            }),
        },
    });
    assert!(state.tab_ui.pinned_409_retry_pending);

    state.apply(Reply::BotOrder(Err("network error".into())));
    assert!(!state.tab_ui.pinned_409_retry_pending);
    assert!(!state.tab_ui.pinned_409_retried);
    assert_eq!(state.sidebar.store.ui_state.pinned_tabs, confirmed);

    // If a newer local edit is queued (pinned_sync_due is Some), failed BotOrder must keep it.
    state.sidebar.store.ui_state.pinned_tabs = vec![confirmed[0].clone(), local_pin.clone()];
    state.tab_ui.pinned_409_retry_pending = true;
    state.tab_ui.pinned_sync_due = Some(10.0);
    state.apply(Reply::BotOrder(Err("network error".into())));
    assert!(!state.tab_ui.pinned_409_retry_pending);
    assert_eq!(state.sidebar.store.ui_state.pinned_tabs.len(), 2);
}

/// M4: Pre-existing `tab-1` / `group-1` in loaded layout must not collide with new tab ids.
#[test]
fn m4_no_id_collision_with_preexisting_tab_1_group_1() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.sidebar.store.ui_state_loaded = true;
    state.overview.store.apply(
        &Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "s1".into(),
            project_id: "p1".into(),
            ..Default::default()
        }])),
    );
    state.pin_session("s1", None);
    state.layout = Some(create_default_session_layout("s1", "tab-1", "group-1", 100));
    state.open_listed("s2");
    let layout = state.layout.as_ref().unwrap();
    assert!(layout.tabs.contains_key("tab-1"));
    assert_eq!(layout.tabs.len(), 2);
    assert_eq!(state.focused_session_id(), Some("s2"));
}

/// M10 + B3: Back (`deselect`) with 3 tabs closes only the focused tab, focuses the previous MRU tab,
/// and swaps drafts cleanly.
#[test]
fn m10_b3_deselect_with_three_tabs_focuses_previous_and_swaps_draft() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    let mut layout = create_default_session_layout("s1", "t1", "g1", 100);
    layout = open_session_op(
        layout,
        "s2",
        NewIds {
            tab_id: "t2".into(),
            group_id: "g1".into(),
        },
        false,
        None,
        200,
    );
    layout = open_session_op(
        layout,
        "s3",
        NewIds {
            tab_id: "t3".into(),
            group_id: "g1".into(),
        },
        false,
        None,
        300,
    );
    state.layout = Some(layout);
    state.drafts.insert("s1".into(), "draft for s1".into());
    state.drafts.insert("s2".into(), "draft for s2".into());
    state.draft = rune::TextEdit::new("draft for s3");
    assert_eq!(state.layout.as_ref().unwrap().tabs.len(), 3);

    state.deselect();
    assert_eq!(state.layout.as_ref().unwrap().tabs.len(), 2);
    assert_eq!(state.focused_session_id(), Some("s2"));
    assert_eq!(
        state.draft.text, "draft for s2",
        "B3: deselect must load the newly focused tab's draft"
    );
}

/// S5: Mod+Shift+T over a preview tab adds a new tab instead of replacing the preview tab.
#[test]
fn s5_reopen_closed_tab_over_preview_adds_tab() {
    let mut h = Harness::new("s5_reopen_over_preview", WIDE);
    h.click("bot-b1");
    h.serve();
    // Open s2 in a second tab, then close it so s2 is in closed_tabs while s1 is the preview tab.
    let layout = h.rt.state.layout.take().unwrap();
    h.rt.state.layout = Some(open_session_op(
        layout,
        "s2",
        NewIds {
            tab_id: "t2".into(),
            group_id: "group-1".into(),
        },
        false,
        None,
        200,
    ));
    h.rt.state.close_focused_tab();
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));
    assert_eq!(h.rt.state.layout.as_ref().unwrap().tabs.len(), 1);

    h.rt.key(mod_shift_t());
    h.serve();
    let layout = h.rt.state.layout.as_ref().unwrap();
    assert_eq!(
        layout.tabs.len(),
        2,
        "Mod+Shift+T must add a tab, not replace preview"
    );
    assert!(find_tab_by_ref(layout, &TabKind::Session, "s1").is_some());
    assert!(find_tab_by_ref(layout, &TabKind::Session, "s2").is_some());
}

/// S6 + Part C: Tooltip texts include `project / workspace` and `(preview — drag or pin to keep)`.
#[test]
fn s6_and_part_c_tooltips_chip_and_icons() {
    let mut h = Harness::new("s6_tooltips_chip", WIDE);
    h.rt.state.apply_sidebar(
        &SidebarWant::Projects,
        Ok(SidebarData::Projects(vec![Project {
            id: "p1".into(),
            name: "mahcode".into(),
            ..Default::default()
        }])),
    );
    h.rt.state.apply_sidebar(
        &SidebarWant::Workspaces("p1".into()),
        Ok(SidebarData::Workspaces(vec![Workspace {
            id: "w1".into(),
            project_id: "p1".into(),
            name: "feat-tabs".into(),
            ..Default::default()
        }])),
    );
    h.rt.state.overview.store.apply(
        &Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "s1".into(),
            project_id: "p1".into(),
            workspace_id: Some("w1".into()),
            ..Default::default()
        }])),
    );
    h.click("bot-b1");
    h.serve();

    let preview_tip =
        mahcode_app::ui::tabs::tab_tooltip(&h.rt.state, &TabKind::Session, "s1", "Waterer", true);
    assert_eq!(
        preview_tip,
        "Waterer · mahcode / feat-tabs (preview — drag or pin to keep)"
    );
    let mem_tip = mahcode_app::ui::tabs::tab_tooltip(
        &h.rt.state,
        &TabKind::Memories,
        "memories",
        "Memories",
        false,
    );
    assert_eq!(mem_tip, "Memories");
    assert!(
        h.rt.find("tab-chip").is_some(),
        "project chip must be shown at >= 1280px"
    );
    // Below 1280px (`xl`), project chip is hidden just like `hidden xl:inline` on the web.
    let mut h_sub_xl = Harness::new("s6_chip_sub_xl", (1000.0, 800.0));
    h_sub_xl.rt.state.apply_sidebar(
        &SidebarWant::Projects,
        Ok(SidebarData::Projects(vec![Project {
            id: "p1".into(),
            name: "mahcode".into(),
            ..Default::default()
        }])),
    );
    h_sub_xl.rt.state.apply_sidebar(
        &SidebarWant::Workspaces("p1".into()),
        Ok(SidebarData::Workspaces(vec![Workspace {
            id: "w1".into(),
            project_id: "p1".into(),
            name: "feat-tabs".into(),
            ..Default::default()
        }])),
    );
    h_sub_xl.rt.state.overview.store.apply(
        &Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "s1".into(),
            project_id: "p1".into(),
            workspace_id: Some("w1".into()),
            ..Default::default()
        }])),
    );
    h_sub_xl.click("bot-b1");
    h_sub_xl.serve();
    assert!(
        h_sub_xl.rt.find("tab-chip").is_none(),
        "project chip must be hidden below 1280px"
    );
}

/// S10: `prune_stale_session_tabs` closes stale session tabs once per workspace when ready.
#[test]
fn s10_prune_stale_session_tabs_runs_once_and_records_close() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.bots_loaded = true;
    state.layout_sync.ensure_workspace(Some("ws-1"));
    state.layout_sync.ready = true;
    state.layout = Some(create_default_session_layout("stale-s", "t1", "g1", 100));
    state.overview.store.apply(
        &Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "live-s".into(),
            project_id: "p1".into(),
            workspace_id: Some("ws-1".into()),
            ..Default::default()
        }])),
    );

    state.apply(Reply::Bots(Ok(vec![])));
    assert!(state.layout.as_ref().unwrap().tabs.is_empty());
    assert!(state.layout_sync.dirty);
}

/// S11: `on_session_deleted` closes locally without pinning or recording layout ops.
#[test]
fn s11_on_session_deleted_closes_locally_without_recording_ops() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.layout_sync.ensure_workspace(Some("ws-1"));
    state.layout_sync.ready = true;
    state.layout = Some(create_default_session_layout("s1", "t1", "g1", 100));

    state.live(Incoming::Messages(vec![ServerMessage::Event(
        Event::SessionDeleted {
            session_id: "s1".into(),
        },
    )]));
    assert!(state.layout.as_ref().unwrap().tabs.is_empty());
    assert!(!state.layout_sync.dirty, "S11 must not record layout ops");
}

/// S12: `pin_session`, `unpin_tab`, `reorder_pinned_tab` all require `ui_state_loaded`.
#[test]
fn s12_pin_actions_require_ui_state_loaded() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.overview.store.apply(
        &Want::Sessions,
        Ok(Data::Sessions(vec![Session {
            id: "s1".into(),
            project_id: "p1".into(),
            ..Default::default()
        }])),
    );
    assert!(!state.sidebar.store.ui_state_loaded);
    state.pin_session("s1", None);
    assert!(state.pinned_tabs().is_empty());
    assert!(state.tab_ui.pinned_sync_due.is_none());
}

/// S13: `Reply::Bots` detects removed bots via `known_bot_sessions` and closes their tabs locally.
#[test]
fn s13_removed_bot_closes_tab_locally() {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.layout_sync.ensure_workspace(Some("ws-1"));
    state.layout_sync.ready = true;
    let bot = Bot {
        id: "b1".into(),
        name: "B1".into(),
        session_id: "s-b1".into(),
        ..Default::default()
    };
    state.apply(Reply::Bots(Ok(vec![bot])));
    state.layout = Some(create_default_session_layout("s-b1", "t1", "g1", 100));

    state.apply(Reply::Bots(Ok(vec![])));
    assert!(state.layout.as_ref().unwrap().tabs.is_empty());
    assert!(!state.layout_sync.dirty);
}
