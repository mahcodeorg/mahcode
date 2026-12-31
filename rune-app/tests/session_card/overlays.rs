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
