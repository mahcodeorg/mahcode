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

#[test]
fn typing_50_chars_in_500_msg_chat_perf() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("composer_500_msgs_perf");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = serde_json::json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    let msgs: Vec<_> = (0..500)
        .map(|i| {
            serde_json::json!({
                "id": format!("m{i}"),
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": format!("Message number {i} with some realistic prose."),
                "created_at": "2026-01-01T00:00:00Z"
            })
        })
        .collect();
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        serde_json::Value::Array(msgs).to_string(),
    )
    .unwrap();

    let source = mahcode_app::model::source::Source::Fixtures(dir);
    let (tx, requests) = std::sync::mpsc::channel();
    let mut state = mahcode_app::ui::State::new(source.name(), tx);
    state.retry();
    mahcode_app::loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    mahcode_app::loader::serve_pending(&mut state, &requests, &source);

    let mut spec = rune::AppSpec::without_init("test", (1200.0, 900.0), mahcode_app::ui::view);
    spec.poll = Some(mahcode_app::ui::poll);
    let mut rt = rune::App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    if let Some((r, _)) = rt.presented("draft") {
        rt.pointer_move(r[0] + 20.0, r[1] + 15.0);
        rt.pointer_down(r[0] + 20.0, r[1] + 15.0);
        rt.pointer_up(r[0] + 20.0, r[1] + 15.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..50 {
        rt.ime(rune::Ime::Commit("a".to_owned()));
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.draft.text.len(), 50);
}
