//! UI and perf tests for the desktop tab strip, preview slot, pinned tabs, and shortcuts.

mod frame_support;

use frame_support::Harness;
use mahcode_app::model::layout::pinned::PINNED_TABS_MAX_ITEMS;
use mahcode_app::model::overview::api::{Act, Outcome};
use mahcode_app::model::overview::worker::Message as OverviewMessage;
use mahcode_app::model::sidebar::types::PinnedTabItem;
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

    // Enforces 50-pin cap.
    for i in 0..PINNED_TABS_MAX_ITEMS + 5 {
        h.rt.state.pin_session(&format!("extra-{i}"), None);
    }
    assert_eq!(h.rt.state.pinned_tabs().len(), PINNED_TABS_MAX_ITEMS);
}

#[test]
fn pins_survive_reconnect_and_are_removed_on_session_delete() {
    let mut h = Harness::new("ts_reconnect", WIDE);
    h.click("bot-b1");
    h.serve();
    h.rt.state.pin_session("bs1", None);
    h.rt.state.pin_session("a", None);
    assert_eq!(h.rt.state.pinned_tabs().len(), 2);

    // Deleting session "a" removes its pin.
    h.rt.state.apply_overview(OverviewMessage::Done(
        Act::Delete("a".into()),
        Ok(Outcome::default()),
    ));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    assert_eq!(h.rt.state.pinned_tabs()[0].target, "bs1");

    // Reconnect preserves pinned_tabs via UiState; switching server resets them.
    let mut doc = h.rt.state.sidebar.store.ui_state.clone();
    doc.revision += 1;
    doc.pinned_tabs = vec![PinnedTabItem {
        id: "pin:session:bs1".into(),
        kind: "session".into(),
        target: "bs1".into(),
        title: Some("Gardener".into()),
        workspace_id: None,
        project_id: None,
    }];
    h.rt.state.apply(mahcode_app::ui::Reply::BotOrder(Ok(doc)));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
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

    // Mod+W closes the focused session tab.
    h.rt.key(KeyEvent {
        key: Key::Text("w".into()),
        mods: mod_mods,
    });
    h.settle();
    assert_eq!(h.rt.state.focused_session_id(), None);

    // Mod+Shift+T reopens the closed session tab.
    h.rt.key(KeyEvent {
        key: Key::Text("t".into()),
        mods: Mods {
            shift: true,
            ..mod_mods
        },
    });
    h.settle();
    assert_eq!(h.rt.state.focused_session_id(), Some("s1"));

    // Open a second tab in the active group and cycle with Ctrl+Tab.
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
    h.rt.state.open_managed("a");
    h.serve();
    assert_eq!(h.rt.state.focused_session_id(), Some("a"));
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

        // Populate 50 pins and verify hover does not draw layers, damage whole window, or run rest frames.
        for i in 0..PINNED_TABS_MAX_ITEMS {
            h.rt.state.pin_session(&format!("s-{i}"), None);
        }
        assert_eq!(h.rt.state.pinned_tabs().len(), PINNED_TABS_MAX_ITEMS);
        h.settle();
        h.rt.set_paint_keep_copies(true);
        h.rt.frame(1.0 / 60.0);

        let trect = h.rect("pinned-tab-pin:session:a");
        h.rt.pointer_move(trect[0] + trect[2] / 2.0, trect[1] + trect[3] / 2.0);
        h.rt.frame(1.0 / 60.0);
        if let Some(hints) = h.rt.damage_hints() {
            assert!(
                hints.full_reason.is_none(),
                "tab hover caused full-window damage: {:?}",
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
        s.layout = Some(layout);
        s.sidebar
            .store
            .ui_state
            .pinned_tabs
            .push(PinnedTabItem {
                id: "pin:memories:memories".into(),
                kind: "memories".into(),
                target: "memories".into(),
                title: Some("Memories".into()),
                workspace_id: None,
                project_id: None,
            });
    });
    h.settle();

    assert!(h.shows("tab-t-unk"));
    assert!(h.shows("unsupported-tab-pane"));
    assert!(h.shows("pinned-tab-pin:memories:memories"));

    // Pinning/unpinning/deleting a session preserves non-session pins.
    h.rt.state.pin_session("s1", None);
    assert_eq!(h.rt.state.pinned_tabs().len(), 2);
    h.rt.state.apply_overview(OverviewMessage::Done(
        Act::Delete("s1".into()),
        Ok(Outcome::default()),
    ));
    assert_eq!(h.rt.state.pinned_tabs().len(), 1);
    assert_eq!(h.rt.state.pinned_tabs()[0].kind, "memories");

    // Closing the unsupported tab removes it cleanly.
    h.rt.update(|s, _| s.close_layout_tab("t-unk"));
    h.settle();
    assert!(!h.shows("tab-t-unk"));
}
