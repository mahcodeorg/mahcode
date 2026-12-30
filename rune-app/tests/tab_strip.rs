//! UI and perf tests for the desktop tab strip, preview slot, pinned tabs, and shortcuts.

mod frame_support;

use frame_support::Harness;
use mahcode_app::model::layout::pinned::PINNED_TABS_MAX_ITEMS;
use mahcode_app::model::overview::api::{Act, Outcome};
use mahcode_app::model::overview::worker::Message as OverviewMessage;
use mahcode_app::model::settings::types::{
    Command, Reply as PrefReply, StampedCommand, StampedReply, UiStateSaveOrigin,
};
use mahcode_app::model::sidebar::types::PinnedTabItem;
use mahcode_app::model::socket::Incoming;
use mahcode_app::ui::State;
use rune::{Key, KeyEvent, Mods, PointerButton};

const WIDE: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 760.0);

#[test]
fn picking_chat_in_sidebar_goes_to_preview_slot_and_replaces_in_place() {
    let mut h = Harness::new("ts_preview", WIDE);
    h.click("bot-b1");
    h.serve();
    assert!(h.shows("tab-strip"));
    assert!(!h.shows("header-bar"));
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));

    // Picking another chat in the sidebar replaces the preview tab in place.
    h.click("bot-b2");
    h.serve();
    assert_eq!(h.rt.state.focused_session_id(), Some("s2"));
    let tab_count = h.rt.state.layout.as_ref().map_or(0, |l| l.tabs.len());
    assert_eq!(tab_count, 1, "preview slot replaces instead of piling up");

    // Phone (< 900 px) never shows the tab strip.
    let mut phone = Harness::new("ts_phone", PHONE);
    phone.click("menu");
    phone.click("bot-b1");
    phone.serve();
    assert!(!phone.shows("tab-strip"));
}

#[test]
fn pin_unpin_middle_click_context_menu_and_50_pin_cap() {
    let mut h = Harness::new("ts_pin", WIDE);
    h.click("bot-b1");
    h.serve();
    let tab_id =
        h.rt.state
            .layout
            .as_ref()
            .and_then(|l| l.groups[&l.active_group_id].active_tab_id.clone())
            .unwrap();

    // Pin via the preview tab's pin button.
    h.click(&format!("pin-tab-{tab_id}"));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    assert_eq!(h.rt.state.pinned_tabs()[0].id, "pin:session:s1");
    assert!(h.shows("pinned-tab-pin:session:s1"));

    // Picking another chat in the sidebar opens in preview slot without overwriting the pin.
    h.click("bot-b2");
    h.serve();
    assert_eq!(h.rt.state.focused_session_id(), Some("s2"));
    assert!(h.shows("pinned-tab-pin:session:s1"));

    // Middle-click on pinned tab unpins it.
    let rect = h.rect("pinned-tab-pin:session:s1");
    let (mx, my) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    h.rt.button_down(mx, my, PointerButton::Middle);
    h.rt.button_up(mx, my, PointerButton::Middle);
    h.settle();
    assert!(h.rt.state.pinned_tabs().is_empty());

    // Right-click preview tab opens context menu with Pin tab + Close tab.
    let active_tid =
        h.rt.state
            .layout
            .as_ref()
            .and_then(|l| l.groups[&l.active_group_id].active_tab_id.clone())
            .unwrap();
    let trect = h.rect(&format!("tab-{active_tid}"));
    h.rt.button_down(
        trect[0] + trect[2] / 2.0,
        trect[1] + trect[3] / 2.0,
        PointerButton::Secondary,
    );
    h.rt.button_up(
        trect[0] + trect[2] / 2.0,
        trect[1] + trect[3] / 2.0,
        PointerButton::Secondary,
    );
    h.settle();
    assert!(h.shows("tab-menu-pin"));
    assert!(h.shows("tab-menu-close"));
    h.click("tab-menu-pin");
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);

    // Enforces 50-pin cap (with real sessions + ui_state_loaded).
    h.rt.state.sidebar.store.ui_state_loaded = true;
    let extra_sessions: Vec<_> = (0..PINNED_TABS_MAX_ITEMS + 5)
        .map(|i| mahcode_app::model::overview::types::Session {
            id: format!("extra-{i}"),
            workspace_id: Some("w1".into()),
            project_id: "p1".into(),
            title: Some(format!("Extra {i}")),
            status: "idle".into(),
            ..Default::default()
        })
        .collect();
    h.rt.state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(
            extra_sessions,
        )),
    );
    for i in 0..PINNED_TABS_MAX_ITEMS + 5 {
        h.rt.state.pin_session(&format!("extra-{i}"), None);
    }
    assert_eq!(h.rt.state.pinned_tabs().len(), PINNED_TABS_MAX_ITEMS);
}

/// Polls at `at` and returns the `pinned_tabs` of the pins PUT sent, if any.
fn pins_put(
    h: &mut Harness,
    commands: &std::sync::mpsc::Receiver<StampedCommand>,
    at: f64,
) -> Option<serde_json::Value> {
    mahcode_app::ui::poll(&mut h.rt.state, at, &mut rune::Tx::at(at));
    let mut sent = None;
    while let Ok(cmd) = commands.try_recv() {
        if let Command::PutUiState { patch, origin, .. } = cmd.command
            && origin == UiStateSaveOrigin::Tabs
        {
            sent = Some(patch["pinned_tabs"].clone());
        }
    }
    sent
}

#[test]
fn pins_survive_reconnect_and_are_removed_on_session_delete() {
    let mut h = Harness::new("ts_reconnect", WIDE);
    h.click("bot-b1");
    h.serve();
    h.rt.state.sidebar.store.ui_state_loaded = true;
    let (pref_tx, pref_rx) = std::sync::mpsc::channel();
    h.rt.state.preferences.connect(pref_tx);
    h.rt.state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
            mahcode_app::model::overview::types::Session {
                id: "bs1".into(),
                workspace_id: Some("w1".into()),
                project_id: "p1".into(),
                title: Some("Gardener".into()),
                status: "idle".into(),
                ..Default::default()
            },
            mahcode_app::model::overview::types::Session {
                id: "a".into(),
                workspace_id: Some("w1".into()),
                project_id: "p1".into(),
                title: Some("Alpha".into()),
                status: "idle".into(),
                ..Default::default()
            },
        ])),
    );
    h.rt.state.pin_session("bs1", None);
    h.rt.state.pin_session("a", None);
    assert_eq!(h.rt.state.pinned_tabs().len(), 2);

    // Deleting session "a" removes its pin.
    h.rt.state.apply_overview(OverviewMessage::Done(
        Act::Delete("a".into()),
        Ok(Outcome::default()),
    ));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    assert_eq!(h.rt.state.pinned_tabs()[0].target_str(), "bs1");

    // 300 ms after the last change one PUT carries the whole array.
    let start = h.rt.clock();
    assert!(pins_put(&mut h, &pref_rx, start).is_none(), "debounced");
    let arr = pins_put(&mut h, &pref_rx, start + 0.5).expect("pins PUT");
    assert_eq!(arr.as_array().unwrap().len(), 1);
    let mut doc = h.rt.state.sidebar.store.ui_state.clone();
    doc.revision += 1;
    h.rt.state.apply_preferences(StampedReply {
        generation: 0,
        reply: PrefReply::UiStateSaved {
            origin: UiStateSaveOrigin::Tabs,
            result: Ok(doc.clone()),
        },
    });

    // A dropped and restored connection keeps the pins and takes what changed meanwhile.
    h.rt.state.live(Incoming::Down);
    h.rt.state.live(Incoming::Up);
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    doc.revision += 1;
    doc.pinned_tabs.insert(
        0,
        PinnedTabItem {
            id: "pin:memories:memories".into(),
            kind: Some("memories".into()),
            target: Some("memories".into()),
            title: Some("Memories".into()),
            workspace_id: None,
            project_id: None,
            extra: Default::default(),
        },
    );
    h.rt.state.apply(mahcode_app::ui::Reply::BotOrder(Ok(doc)));
    assert_eq!(h.rt.state.pinned_tabs().len(), 2);

    // The next write keeps the entries this app does not make itself.
    h.rt.state.pin_session("s1", None);
    let later = h.rt.clock() + 2.0;
    let arr = pins_put(&mut h, &pref_rx, later).expect("pins PUT");
    let arr = arr.as_array().unwrap();
    assert_eq!(arr.len(), 3);
    assert!(arr.iter().any(|v| v["kind"] == "memories"));

    // Switching server resets pinned_tabs.
    h.rt.state
        .servers
        .servers
        .push(mahcode_app::model::servers::Server {
            id: "srv-b".into(),
            name: "B".into(),
            base_url: "http://127.0.0.1:1".into(),
            ..Default::default()
        });
    assert_eq!(
        h.rt.state.switch_server_anyway("srv-b"),
        mahcode_app::ui::SwitchOutcome::Switched
    );
    assert!(h.rt.state.pinned_tabs().is_empty());
}

#[test]
fn shortcuts_mod_w_mod_shift_t_and_ctrl_tab() {
    let mut h = Harness::new("ts_keys", WIDE);
    h.click("bot-b1");
    h.serve();
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));

    let mod_mods = if cfg!(target_os = "macos") {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    } else {
        Mods {
            ctrl: true,
            ..Mods::default()
        }
    };

    // Mod+W with sync ready closes the focused session tab and draws 0 frames at rest.
    if let Some((ws, seq)) = h.rt.state.layout_sync.ensure_workspace(Some("w1")) {
        h.rt.state.apply(mahcode_app::ui::Reply::WorkspaceLayout {
            workspace_id: ws,
            seq,
            result: Ok(mahcode_app::model::layout::LayoutDocument {
                workspace_id: "w1".into(),
                revision: 1,
                layout: h.rt.state.layout.clone(),
            }),
        });
    }
    h.rt.key(KeyEvent {
        key: Key::Text("w".into()),
        mods: mod_mods,
    });
    h.settle();
    assert_eq!(h.rt.state.focused_session_id(), None);
    assert_eq!(h.rt.state.layout.as_ref().map_or(0, |l| l.tabs.len()), 0);
    // Advance past the 300 ms layout-sync debounce, settle, then verify 0 frames at rest.
    h.rt.frame(0.5);
    h.settle();
    assert!(
        h.rt.state.layout_sync.debounce_due.is_none(),
        "M1: debounce_due must be cleared after flush"
    );
    assert!(!h.rt.state.layout_sync.dirty);
    h.click("show-sidebar");
    h.settle();
    let mut drawn = 0;
    for _ in 0..60 {
        let t = h.rt.clock() + 1.0 / 60.0;
        if h.rt.animating() || h.rt.wake_deadline().is_some_and(|d| d <= t + 1e-9) {
            h.rt.frame(1.0 / 60.0);
            drawn += 1;
        } else {
            h.rt.frame(0.0);
        }
    }
    assert_eq!(
        drawn, 0,
        "Mod+W on last tab with sync ready must draw 0 frames at rest"
    );
    h.click("show-sidebar");
    h.settle();

    // Mod+Shift+T reopens the closed session tab (actually adds a tab back).
    h.rt.key(KeyEvent {
        key: Key::Text("t".into()),
        mods: Mods {
            shift: true,
            ..mod_mods
        },
    });
    h.settle();
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));
    assert_eq!(h.rt.state.layout.as_ref().map_or(0, |l| l.tabs.len()), 1);

    // Mod+W with no layout does not panic or open anything.
    let mut no_layout = Harness::new("ts_no_layout", WIDE);
    no_layout.rt.key(KeyEvent {
        key: Key::Text("w".into()),
        mods: mod_mods,
    });
    no_layout.settle();
    assert!(no_layout.rt.state.layout.is_none());

    // Pin s1 (keep it in Sessions) so opening a keeps s1 as a tab, then cycle with Ctrl+Tab.
    h.rt.state.sidebar.store.ui_state_loaded = true;
    h.rt.state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
            mahcode_app::model::overview::types::Session {
                id: "s1".into(),
                workspace_id: Some("w1".into()),
                project_id: "p1".into(),
                title: Some("Watering schedule".into()),
                status: "idle".into(),
                ..Default::default()
            },
            mahcode_app::model::overview::types::Session {
                id: "a".into(),
                workspace_id: Some("w1".into()),
                project_id: "p1".into(),
                title: Some("Alpha".into()),
                status: "idle".into(),
                ..Default::default()
            },
        ])),
    );
    // Open it again so the workspace's saved layout is loaded before pinning.
    h.rt.state.open_managed("s1");
    h.serve();
    h.rt.state.pin_session("s1", None);
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    h.rt.state.open_managed("a");
    h.serve();
    assert_eq!(h.rt.state.focused_session_id(), Some("a"));
    assert_eq!(h.rt.state.layout.as_ref().unwrap().tabs.len(), 2);
    h.rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    h.settle();
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));
}

#[test]
fn drop_to_pin_from_sidebar_and_perf_50_pins() {
    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        let mut h = Harness::build("ts_perf", WIDE, "icon:coffee", mahcode_app::ui::view);
        h.rt.state.overview.store.apply(
            &mahcode_app::model::overview::api::Want::Sessions,
            Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
                mahcode_app::model::overview::types::Session {
                    id: "a".into(),
                    workspace_id: Some("w1".into()),
                    project_id: "p1".into(),
                    title: Some("Alpha".into()),
                    status: "idle".into(),
                    ..Default::default()
                },
            ])),
        );
        h.click("bot-b1");
        h.serve();

        // Dragging a sidebar session row onto the tab strip pins it.
        let src = h.rect("sess-a");
        let dst = h.rect("tab-strip-list");
        let sx = src[0] + src[2] / 2.0;
        let sy = src[1] + src[3] / 2.0;
        let dx = dst[0] + dst[2] / 2.0;
        let dy = dst[1] + dst[3] / 2.0;
        h.rt.button_down(sx, sy, PointerButton::Primary);
        h.rt.pointer_move(sx + 10.0, sy);
        h.rt.frame(1.0 / 60.0);
        h.rt.pointer_move(dx, dy);
        h.rt.frame(1.0 / 60.0);
        h.rt.button_up(dx, dy, PointerButton::Primary);
        h.settle();
        assert!(h.shows("pinned-tab-pin:session:a"));

        // Hover on preview tab (while visible, before 50 pins scroll it offscreen) must not cause full-window damage.
        h.rt.set_paint_keep_copies(true);
        h.settle();
        let preview_tid =
            h.rt.state
                .layout
                .as_ref()
                .and_then(|l| l.groups[&l.active_group_id].active_tab_id.clone())
                .unwrap();
        let prect = h.rect(&format!("tab-{preview_tid}"));
        h.rt.pointer_move(prect[0] + prect[2] / 2.0, prect[1] + prect[3] / 2.0);
        h.rt.frame(1.0 / 60.0);
        let preview_hints =
            h.rt.damage_hints()
                .expect("preview tab hover with paint_keep_copies must yield damage hints");
        assert!(
            preview_hints.full_reason.is_none(),
            "preview tab hover caused full-window damage: {:?}",
            preview_hints.full_reason
        );

        // Hover on pinned tab and switch between tabs (before 50-pin overflow) must yield local damage hints.
        let pin_a_rect = h.rect("pinned-tab-pin:session:a");
        h.rt.pointer_move(
            pin_a_rect[0] + pin_a_rect[2] / 2.0,
            pin_a_rect[1] + pin_a_rect[3] / 2.0,
        );
        h.rt.frame(1.0 / 60.0);
        let pin_hints =
            h.rt.damage_hints()
                .expect("pinned tab hover must yield damage hints");
        assert!(
            pin_hints.full_reason.is_none(),
            "pinned tab hover caused full-window damage: {:?}",
            pin_hints.full_reason
        );

        h.rt.button_down(
            pin_a_rect[0] + pin_a_rect[2] / 2.0,
            pin_a_rect[1] + pin_a_rect[3] / 2.0,
            PointerButton::Primary,
        );
        h.rt.button_up(
            pin_a_rect[0] + pin_a_rect[2] / 2.0,
            pin_a_rect[1] + pin_a_rect[3] / 2.0,
            PointerButton::Primary,
        );
        h.rt.frame(1.0 / 60.0);
        if let Some(switch_hints) = h.rt.damage_hints() {
            assert!(
                switch_hints.full_reason.is_none(),
                "tab switch caused full-window damage: {:?}",
                switch_hints.full_reason
            );
        }

        // Populate 50 pins with real sessions and verify hover does not damage whole window or run rest frames.
        h.rt.state.sidebar.store.ui_state_loaded = true;
        let real_sessions: Vec<_> = (0..PINNED_TABS_MAX_ITEMS)
            .map(|i| mahcode_app::model::overview::types::Session {
                id: format!("s-{i}"),
                workspace_id: Some("w1".into()),
                project_id: "p1".into(),
                title: Some(format!("Session {i}")),
                status: "idle".into(),
                ..Default::default()
            })
            .collect();
        h.rt.state.overview.store.apply(
            &mahcode_app::model::overview::api::Want::Sessions,
            Ok(mahcode_app::model::overview::api::Data::Sessions(
                real_sessions,
            )),
        );
        for i in 0..PINNED_TABS_MAX_ITEMS {
            h.rt.state.pin_session(&format!("s-{i}"), None);
        }
        assert_eq!(h.rt.state.pinned_tabs().len(), PINNED_TABS_MAX_ITEMS);
        h.settle();

        let trect = h.rect("pinned-tab-pin:session:a");
        h.rt.pointer_move(-10.0, -10.0);
        h.rt.frame(1.0 / 60.0);
        h.rt.pointer_move(trect[0] + trect[2] / 2.0, trect[1] + trect[3] / 2.0);
        let drew = h.rt.frame(1.0 / 60.0);
        assert!(
            drew,
            "50-pin hover must redraw (hovered={:?}, trect={trect:?})",
            h.rt.state.tab_ui.hovered_pinned
        );
        if let Some(hints) = h.rt.damage_hints() {
            assert!(
                hints.full_reason.is_none(),
                "50-pin tab hover caused full-window damage: {:?}",
                hints.full_reason
            );
        }

        // Close sidebar so only the tab strip + chat are on screen, then verify 0 frames at rest.
        h.click("show-sidebar");
        h.settle();
        let mut drawn = 0;
        for _ in 0..60 {
            let t = h.rt.clock() + 1.0 / 60.0;
            if h.rt.animating() || h.rt.wake_deadline().is_some_and(|d| d <= t + 1e-9) {
                h.rt.frame(1.0 / 60.0);
                drawn += 1;
            } else {
                h.rt.frame(0.0);
            }
        }
        assert_eq!(drawn, 0, "tab strip must draw 0 frames at rest");
        let _ = State::pin_session;
    });
}

#[test]
fn unsupported_tabs_show_in_strip_can_close_and_preserve_non_session_pins() {
    let mut h = Harness::new("ts_unsupported", WIDE);
    let mut layout =
        mahcode_app::model::layout::create_default_session_layout("s1", "t1", "g1", 1000);
    layout = mahcode_app::model::layout::open_tab(
        layout,
        mahcode_app::model::layout::OpenTabInput {
            id: "t-unk".into(),
            kind: mahcode_app::model::layout::TabKind::Other("canvas".into()),
            ref_id: "board-1".into(),
            title: Some("Whiteboard".into()),
            pinned: None,
            created_at: None,
        },
        None,
        1001,
    );
    h.rt.update(|s, _| {
        s.sidebar.store.ui_state_loaded = true;
        s.layout = Some(layout);
        s.sidebar.store.ui_state.pinned_tabs.push(PinnedTabItem {
            id: "pin:memories:memories".into(),
            kind: Some("memories".into()),
            target: Some("memories".into()),
            title: Some("Memories".into()),
            workspace_id: None,
            project_id: None,
            extra: Default::default(),
        });
    });
    h.settle();

    assert!(h.shows("tab-t-unk"));
    assert!(h.shows("unsupported-tab-pane"));
    assert!(h.shows("pinned-tab-pin:memories:memories"));

    // Non-session tab context menu must NOT offer Pin.
    let urect = h.rect("tab-t-unk");
    h.rt.button_down(
        urect[0] + urect[2] / 2.0,
        urect[1] + urect[3] / 2.0,
        PointerButton::Secondary,
    );
    h.rt.button_up(
        urect[0] + urect[2] / 2.0,
        urect[1] + urect[3] / 2.0,
        PointerButton::Secondary,
    );
    h.settle();
    assert!(h.shows("tab-menu-close"));
    assert!(!h.shows("tab-menu-pin"));
    h.click("tab-t-unk");
    h.settle();

    // Dragging a non-session tab onto the tab strip does NOT pin it.
    let dst = h.rect("tab-strip-list");
    h.rt.button_down(
        urect[0] + urect[2] / 2.0,
        urect[1] + urect[3] / 2.0,
        PointerButton::Primary,
    );
    h.rt.pointer_move(urect[0] + 15.0, urect[1] + urect[3] / 2.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_move(dst[0] + dst[2] / 2.0, dst[1] + dst[3] / 2.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.button_up(
        dst[0] + dst[2] / 2.0,
        dst[1] + dst[3] / 2.0,
        PointerButton::Primary,
    );
    h.settle();
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);

    // Clicking pinned Memories opens the managed memories view.
    h.click("pinned-tab-pin:memories:memories");
    h.settle();
    assert!(h.shows("memories-header"));

    // Pinning/unpinning/deleting a session preserves non-session pins.
    h.rt.state.pin_session("s1", None);
    assert_eq!(h.rt.state.pinned_tabs().len(), 2);
    h.rt.state.apply_overview(OverviewMessage::Done(
        Act::Delete("s1".into()),
        Ok(Outcome::default()),
    ));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    assert_eq!(h.rt.state.pinned_tabs()[0].kind_str(), "memories");

    // Closing the unsupported tab removes it cleanly.
    h.rt.update(|s, _| s.close_layout_tab("t-unk"));
    h.settle();
    assert!(!h.shows("tab-t-unk"));
}
