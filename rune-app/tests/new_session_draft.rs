//! A new session is a draft until its first message: what is asked of the daemon, in which order,
//! and that nothing is asked before.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::ActivePage;
use rune::Key;

fn draft(server: &Server) -> Window {
    let mut w = Window::open(server, WIDE);
    w.update(|s| s.open_draft_in_workspace("w1", None));
    w.click("new-session-text");
    w
}

fn send(w: &mut Window, words: &str) {
    w.type_text(words);
    w.click("send");
    w.serve();
}

#[test]
fn opening_and_typing_ask_the_daemon_for_nothing() {
    let server = Server::start();
    let mut w = draft(&server);
    w.type_text("water the basil");
    w.serve();
    assert!(server.writes().is_empty(), "{:?}", server.writes());
    assert!(server.all().is_empty());
    assert!(w.messages().is_empty());
    assert_eq!(w.rt.state.chat_id(), None);
}

#[test]
fn a_workspace_draft_creates_sets_the_model_and_sends() {
    let server = Server::start();
    // The daemon gave the session its own default.
    server.once(
        "GET /api/sessions/made",
        200,
        session_json("made", Some("w1"), Some("acme/quill")),
    );
    let mut w = draft(&server);
    send(&mut w, "water the basil");
    let seen: Vec<String> = server.all().iter().map(Recorded::line).take(3).collect();
    assert_eq!(
        seen,
        [
            "POST /api/workspaces/w1/sessions",
            "GET /api/sessions/made",
            "PATCH /api/sessions/made",
        ]
    );
    let all = server.all();
    assert_eq!(all[0].json(), serde_json::json!({ "model": "acme/swift" }));
    assert_eq!(
        all[2].json(),
        serde_json::json!({ "selected_model": "acme/swift" })
    );
    assert_eq!(
        w.messages(),
        [("made".to_owned(), "water the basil".to_owned())]
    );
    // The draft became the session's chat, in the same place.
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert_eq!(w.rt.state.chat_id().as_deref(), Some("made"));
    assert_eq!(w.rt.state.draft.text, "");
    assert!(!w.shows("new-session-title"));
}

#[test]
fn a_project_without_a_workspace_uses_the_project_route() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        s.sidebar.store.workspaces.clear();
        s.open_draft_in_project("p1");
    });
    w.click("new-session-text");
    send(&mut w, "hello");
    let all = server.all();
    assert_eq!(all[0].line(), "POST /api/sessions");
    assert_eq!(
        all[0].json(),
        serde_json::json!({ "project_id": "p1", "agent": "Code", "title": "Interactive Session" })
    );
    assert_eq!(all[1].line(), "PATCH /api/sessions/made");
    assert_eq!(w.messages(), [("made".to_owned(), "hello".to_owned())]);
}

#[test]
fn enter_and_a_click_make_one_session() {
    let server = Server::start();
    let mut w = draft(&server);
    w.type_text("once");
    w.press(Key::Enter);
    w.click("send");
    w.press(Key::Enter);
    w.serve();
    let made = server
        .writes()
        .iter()
        .filter(|l| l.starts_with("POST /api/workspaces"))
        .count();
    assert_eq!(made, 1);
    assert_eq!(w.messages().len(), 1);
}

#[test]
fn a_chosen_model_goes_with_the_session() {
    let server = Server::start();
    let mut w = draft(&server);
    w.update(|s| s.change_model("acme/quill".to_owned()));
    w.serve();
    assert!(server.writes().is_empty(), "picking asks nothing");
    w.click("new-session-text");
    send(&mut w, "hi");
    assert_eq!(
        server.all()[0].json(),
        serde_json::json!({ "model": "acme/quill" })
    );
    assert_eq!(w.rt.state.last_model.as_deref(), Some("acme/quill"));
}

#[test]
fn each_workspace_keeps_its_own_text() {
    let server = Server::start();
    let mut w = draft(&server);
    w.type_text("for the checkout");
    w.update(|s| s.open_draft_in_workspace("w2", None));
    assert_eq!(w.rt.state.draft_text().text, "");
    w.click("new-session-text");
    w.type_text("for the sensors");
    // Away to a chat and back.
    w.update(|s| s.open_listed("old"));
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert_eq!(
        w.rt.state.draft.text, "",
        "a draft's text stays out of chats"
    );
    w.update(|s| s.open_draft_in_workspace("w1", None));
    assert_eq!(w.rt.state.draft_text().text, "for the checkout");
    w.update(|s| s.open_draft_in_workspace("w2", None));
    assert_eq!(w.rt.state.draft_text().text, "for the sensors");
}

#[test]
fn no_request_and_no_command_names_the_draft() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| s.open_listed("old"));
    w.serve();
    w.update(|s| s.open_draft_in_workspace("w1", None));
    w.click("new-session-text");
    w.type_text("secret");
    // Coming back to the window must not mark the covered chat read.
    w.update(|s| s.set_focused(true));
    w.rt.key(rune::KeyEvent {
        key: Key::Tab,
        mods: rune::Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    w.update(|s| s.open_draft_in_workspace("w1", None));
    w.click("send");
    w.serve();
    for request in server.all() {
        assert!(!request.path.contains("new:") && !request.path.contains("new%3A"));
        assert!(!request.body.contains("new:"), "{}", request.body);
    }
    for command in w.sent.lock().unwrap().iter() {
        let words = format!("{command:?}");
        assert!(!words.contains("new:"), "{words}");
        assert!(!matches!(command, Command::Cancel { .. }), "{words}");
    }
}

#[test]
fn a_draft_placeholder_says_ask_mahcode_and_waits_while_offline() {
    fn placeholder(rt: &rune::Runtime<mahcode_app::ui::State>) -> String {
        fn find(v: &serde_json::Value) -> Option<String> {
            match v {
                serde_json::Value::Object(map) => {
                    if map.get("key").and_then(serde_json::Value::as_str)
                        == Some("new-session-text")
                    {
                        return map
                            .get("placeholder")
                            .and_then(serde_json::Value::as_str)
                            .map(|s| s.trim_start_matches('\u{2009}').to_owned());
                    }
                    map.values().find_map(find)
                }
                serde_json::Value::Array(items) => items.iter().find_map(find),
                _ => None,
            }
        }
        let tree: serde_json::Value =
            serde_json::from_str(&rt.accessibility_json().to_string()).expect("valid a11y json");
        find(&tree).expect("new-session-text placeholder")
    }

    let server = Server::start();
    let mut w = draft(&server);
    assert_eq!(placeholder(&w.rt), "Ask Mahcode");
    w.update(|s| s.lost = true);
    assert_eq!(placeholder(&w.rt), "Waiting for connection…");
    w.update(|s| s.lost = false);
    assert_eq!(placeholder(&w.rt), "Ask Mahcode");
}
