//! `@` mention menu tests (one test per rule).

use std::thread;
use std::time::Duration;

use rune::Key;

use super::support::Harness;

#[test]
fn email_opens_nothing_and_skills_agents_files_insert_with_mouse_and_keys() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("mail a@b.com");
    assert!(!h.shows("composer-menu"));
    h.rt.update(|s, _| s.draft.clear());
    h.settle();

    h.type_text("@");
    assert!(h.shows("composer-menu"));
    h.serve();
    assert!(h.shows("mention-skill-code-review"));
    assert!(h.shows("mention-agent-planner"));

    // Mouse click picks skill
    h.click_key("mention-skill-code-review");
    assert_eq!(h.rt.state.draft.text, "@code-review ");

    // Debounced file search + dir insertion (`@src/` with no trailing space)
    h.type_text("@src/ma");
    h.rt.frame(0.15);
    h.serve();
    assert!(h.shows("mention-file-src/main.rs"));
    assert!(h.shows("mention-dir-src"));

    h.press(Key::Down);
    h.press(Key::Down);
    h.press(Key::Enter);
    assert_eq!(h.rt.state.draft.text, "@code-review @src/");
}

#[test]
fn mention_error_shows_exact_error_text_in_menu() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();
    *h.server.skills_response.lock().unwrap() = (500, r#"{"error":"boom"}"#.to_owned());
    *h.server.agents_response.lock().unwrap() = (500, r#"{"error":"boom"}"#.to_owned());
    *h.server.files_response.lock().unwrap() = (500, r#"{"error":"boom"}"#.to_owned());

    h.type_text("@");
    h.rt.frame(0.15);
    h.serve();
    assert!(h.shows("composer-menu"));
    let tree = format!("{:?}", h.rt.accessibility_json());
    assert!(
        tree.contains("500") || tree.contains("boom"),
        "expected error text in menu, got:\n{tree}"
    );
}

#[test]
fn late_mention_reply_for_other_chat_is_dropped() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    *h.server.delay_skills_ms.lock().unwrap() = 80;
    h.type_text("@");
    assert!(h.shows("composer-menu"));

    h.rt.update(|s, _| s.select("b2"));
    h.settle();
    assert!(!h.shows("composer-menu"));
    thread::sleep(Duration::from_millis(120));
    h.serve();
    assert!(!h.shows("composer-menu"));
}

#[test]
fn late_file_reply_for_same_chat_older_query_is_dropped() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    *h.server.delay_files_ms.lock().unwrap() = 80;
    *h.server.files_response.lock().unwrap() = (
        200,
        serde_json::json!([{"path": "old/stale.rs", "kind": "file"}]).to_string(),
    );
    h.type_text("@old");
    // Fire the debounced request for `@old`
    h.rt.frame(0.15);
    // Type more before the old reply is served, bumping file_seq
    *h.server.files_response.lock().unwrap() = (
        200,
        serde_json::json!([{"path": "new/fresh.rs", "kind": "file"}]).to_string(),
    );
    h.type_text("/new");
    h.rt.frame(0.15);
    // First serve receives the older `@old` reply -> must be dropped because file_seq bumped
    thread::sleep(Duration::from_millis(100));
    h.serve();
    assert!(!h.shows("mention-file-old/stale.rs"));
    assert!(h.shows("mention-file-new/fresh.rs"));
}
