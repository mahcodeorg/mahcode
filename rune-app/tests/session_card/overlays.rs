use super::*;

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
