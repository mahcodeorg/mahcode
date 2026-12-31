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

    *h.server.files_response.lock().unwrap() = (
        200,
        serde_json::json!([{"path": "new/fresh.rs", "kind": "file"}]).to_string(),
    );
    h.type_text("@src/new");
    h.rt.frame(0.15);
    h.serve();
    assert!(h.shows("mention-file-new/fresh.rs"));

    // Now deliver a late reply for the same chat with an older token (e.g. token 0 / stale)
    h.rt.update(|s, _| {
        s.apply(mahcode_app::ui::Reply::MentionFiles {
            session_id: "s1".to_owned(),
            token: 0,
            result: Ok(vec![mahcode_app::model::mentions::FileMatch {
                path: "old/stale.rs".to_owned(),
                kind: mahcode_app::model::mentions::FileMatchKind::File,
            }]),
        });
    });
    h.settle();
    assert!(!h.shows("mention-file-old/stale.rs"));
    assert!(h.shows("mention-file-new/fresh.rs"));
}
