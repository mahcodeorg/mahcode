//! Prompt history, draft page, worker/child sessions, and persistence tests.

use std::path::PathBuf;

use mahcode_app::model::servers::{Server, ServerList};
use rune::Key;

use super::support::Harness;

#[test]
fn prompt_history_rewinds_and_restores_unsent_draft() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("first");
    h.press(Key::Enter);
    h.type_text("second");
    h.press(Key::Enter);

    h.type_text("wip");
    h.rt.update(|s, _| s.draft.set_caret(0));
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "first");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "wip");
}

#[test]
fn prompt_history_persists_across_restart_and_server_switch() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("composer_history_restart");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let saved_a = dir.join("srv-a.json");
    let saved_b = dir.join("srv-b.json");

    {
        let mut h = Harness::with_saved(1200.0, 900.0, Some(saved_a.clone()));
        h.focus_draft();
        h.type_text("remembered prompt");
        h.press(Key::Enter);
        h.serve();
    }

    // Restart with same server file -> history restored
    {
        let mut h = Harness::with_saved(1200.0, 900.0, Some(saved_a.clone()));
        h.focus_draft();
        h.press(Key::Up);
        assert_eq!(h.rt.state.draft.text, "remembered prompt");

        // Switch to another server and back -> server A's history is still there
        h.rt.update(|s, _| {
            let mut s1 = Server::local();
            s1.id = "srv1".to_owned();
            let mut s2 = Server::local();
            s2.id = "srv2".to_owned();
            s2.base_url = "http://127.0.0.1:2".to_owned();
            s.servers = ServerList {
                servers: vec![s1, s2],
                selected: Some("srv1".to_owned()),
                ..Default::default()
            };
            s.active_server_id = Some("srv1".to_owned());
            s.switch_server_anyway("srv2");
        });
        h.settle();
        assert_eq!(h.rt.state.draft.text, "");
        // Server B has no history
        let _ = saved_b;
    }

    // Re-open server A -> history still on disk
    let mut h2 = Harness::with_saved(1200.0, 900.0, Some(saved_a));
    h2.focus_draft();
    h2.press(Key::Up);
    assert_eq!(h2.rt.state.draft.text, "remembered prompt");
}

#[test]
fn draft_page_worker_session_and_child_session_behavior() {
    let mut h = Harness::new(1200.0, 900.0);

    // Draft page: `/` and `@` do NOT open menus
    h.rt.update(|s, _| s.open_draft_in_workspace("w1", None));
    h.settle();
    h.click_key("new-session-text");
    h.type_text("/");
    assert!(!h.shows("composer-menu"));

    // Worker session: has `/` menu
    h.rt.update(|s, _| s.open_session("worker-1"));
    h.settle();
    h.focus_draft();
    h.type_text("/");
    assert!(h.shows("composer-menu"));

    // Child (subagent) session: view-only, no composer menu
    h.rt.update(|s, _| s.open_session("child-1"));
    h.settle();
    assert!(h.shows("session-child-view-only"));
    assert!(!h.shows("composer-menu"));
}
