use super::*;
use rune::TouchPhase;

#[test]
fn file_dialog_and_card_menu_count_as_overlay_open() {
    let mut h = Harness::new("card-overlay-open", PHONE);
    h.open("plain");
    assert!(!h.rt.state.overlay_open());

    h.click("overview-toggle");
    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));
    assert!(
        h.rt.state.overlay_open(),
        "file dialog must count in overlay_open()"
    );
    h.click("file-diff-done");
    assert!(!h.rt.state.overlay_open());

    let mut wide = Harness::new("card-menu-overlay-open", WIDE);
    wide.open("plain");
    assert!(!wide.rt.state.overlay_open());
    wide.click("session-card-options");
    assert!(wide.shows("session-card-menu"));
    assert!(
        wide.rt.state.overlay_open(),
        "card options menu must count in overlay_open()"
    );
}

#[test]
fn file_dialog_and_menu_clear_on_switch_and_pages() {
    let mut h = Harness::new("card-clear-on-switch", WIDE);
    h.open("plain");
    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));

    // Switch to another session and back: the file dialog must not outlive its chat.
    h.open("work");
    assert!(
        h.rt.state.session_card.file.is_none(),
        "file dialog should be cleared when switching sessions"
    );
    h.open("plain");
    assert!(!h.shows("file-diff"));

    // Card menu clears when opening a page.
    h.click("session-card-options");
    assert!(h.shows("session-card-menu"));
    h.rt.update(|s, _| s.open_automations_page());
    h.serve();
    assert!(!h.rt.state.session_card.menu_open);

    // File dialog clears when opening Memories page.
    h.open("plain");
    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));
    h.rt.update(|s, _| s.open_memories_page());
    h.serve();
    assert!(h.rt.state.session_card.file.is_none());
}

#[test]
fn medium_popover_closes_on_open_diff_and_jump_to_chat() {
    use mahcode_app::ui::overview::Place;

    let mut h = Harness::new("card-medium-close-popover", MEDIUM);
    h.open("plain");
    h.click("overview-toggle");
    assert!(h.rt.state.overview.open_in(Place::Over));

    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));
    assert!(
        !h.rt.state.overview.open_in(Place::Over),
        "opening a diff should close the medium popover"
    );
    h.click("file-diff-done");

    h.click("overview-toggle");
    assert!(h.rt.state.overview.open_in(Place::Over));
    h.click("session-card-jump-garden/beds.md");
    assert!(
        !h.rt.state.overview.open_in(Place::Over),
        "jumping to chat should close the medium popover"
    );
}

#[test]
fn options_menu_not_clipped_in_low_card_dismisses_and_deletes_private_session() {
    use mahcode_app::model::overview::api::{Data, Want};
    use mahcode_app::model::overview::types::Session;

    // Low window so the card is short, yet tall enough for the menu below the header.
    let mut h = Harness::new("card-low-menu", (1500.0, 200.0));
    h.open("plain");
    h.click("session-card-options");
    assert!(h.shows("session-card-menu"));
    let menu = h.rect("session-card-menu").expect("menu rect");
    let refresh = h
        .rect("session-card-menu-refresh")
        .expect("refresh item rect");
    assert!(
        refresh[1] + refresh[3] <= menu[1] + menu[3] + 1.0,
        "menu item must not be clipped by the card: menu={menu:?} refresh={refresh:?}"
    );
    // The menu must not be ancestor-clipped inside the card either: check the card's bottom vs menu's bottom.
    let card_el =
        h.rt.elements()
            .into_iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("session-card-plain-"))
            })
            .expect("card element");
    let card = h.rect(card_el.key.as_deref().unwrap()).expect("card rect");
    assert!(
        menu[1] + menu[3] <= 200.0 && menu[3] >= 60.0,
        "menu should keep its full height outside the low card ({card:?}): menu={menu:?}"
    );
    // Verify the menu is NOT a descendant of the clipped card element.
    let menu_el =
        h.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("session-card-menu"))
            .expect("menu element");
    assert!(
        !menu_el.path.starts_with(&format!("{}/", card_el.path)),
        "menu must be mounted outside the clipped card: menu_path={} card_path={}",
        menu_el.path,
        card_el.path
    );

    // Escape closes the menu and returns focus to the options button.
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.serve();
    assert!(!h.shows("session-card-menu"));
    assert_eq!(h.rt.presented_focus_key(), Some("session-card-options"));

    // Press outside closes the menu.
    h.click("session-card-options");
    assert!(h.shows("session-card-menu"));
    h.rt.pointer_down(20.0, 20.0);
    h.rt.pointer_up(20.0, 20.0);
    h.serve();
    assert!(!h.shows("session-card-menu"));

    // Private session of a bot: "Delete" opens the delete confirmation.
    let mut wide = Harness::new("card-private-delete", WIDE);
    wide.rt.update(|s, _| {
        let mut sessions = s
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .to_vec();
        sessions.push(Session {
            id: "priv".into(),
            owner_session_id: Some("s1".into()),
            title: Some("Private note".into()),
            status: "idle".into(),
            private: true,
            ..Session::default()
        });
        s.overview
            .store
            .apply(&Want::Sessions, Ok(Data::Sessions(sessions)));
    });
    wide.open("priv");
    wide.click("session-card-options");
    assert!(wide.shows("session-card-menu-delete"));
    wide.click("session-card-menu-delete");
    assert!(
        wide.rt.state.overview.deleting.is_some(),
        "Delete in card menu should ask before deleting a private session"
    );
}

#[test]
fn reset_on_server_switch_clears_session_card() {
    use mahcode_app::model::servers::Server;

    let mut h = Harness::new("card-server-switch", WIDE);
    h.open("plain");
    h.click("session-card-changes");
    h.click("session-card-options");
    assert!(h.rt.state.session_card.changes_open);
    assert!(h.rt.state.session_card.menu_open);
    assert!(h.rt.state.session_card.summary("plain").is_some());

    h.rt.update(|s, _| {
        s.servers.servers.push(Server {
            id: "srv-2".into(),
            name: "Second".into(),
            base_url: "http://127.0.0.1:4199".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        s.switch_server_anyway("srv-2");
    });
    assert!(!h.rt.state.session_card.changes_open);
    assert!(!h.rt.state.session_card.menu_open);
    assert!(h.rt.state.session_card.file.is_none());
    assert!(h.rt.state.session_card.summary("plain").is_none());
    assert!(h.rt.state.session_card.asked_automations.is_empty());
}

#[test]
fn medium_popover_hangs_under_its_opener() {
    let mut h = Harness::new("card-under-opener", MEDIUM);
    h.open("plain");
    h.click("overview-toggle");
    let opener = h.rect("overview-toggle").expect("opener");
    let refresh = h.rect("session-card-refresh").expect("card header");
    assert!(
        refresh[1] >= opener[1] + opener[3],
        "the card covers its opener: opener={opener:?} refresh={refresh:?}"
    );
}

#[test]
fn a_menu_left_open_on_a_wide_window_does_not_stop_the_drawer_swipe() {
    let mut h = Harness::new("card-menu-turned", WIDE);
    h.open("plain");
    h.click("session-card-options");
    assert!(h.shows("session-card-menu"));
    h.rt.set_viewport(PHONE, 1.0);
    h.serve();
    assert!(!h.shows("session-card-menu"));

    h.rt.touch(1, TouchPhase::Started, 40.0, 300.0, 100.0);
    for i in 1..=10u8 {
        let step = f64::from(i) * 0.02;
        let x = 40.0 + 24.0 * f32::from(i);
        h.rt.touch(1, TouchPhase::Moved, x, 300.0, 100.0 + step);
        h.rt.frame(0.02);
    }
    h.rt.touch(1, TouchPhase::Ended, 280.0, 300.0, 100.2);
    h.settle();
    assert!(h.rt.state.drawer.is_open());
}
