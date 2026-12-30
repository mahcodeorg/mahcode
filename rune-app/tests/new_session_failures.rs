//! A creation the daemon refuses at each step, a retry, and leaving while it runs.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::ui::ActivePage;

fn draft(server: &Server) -> Window {
    let mut w = Window::open(server, WIDE);
    w.update(|s| s.open_draft_in_workspace("w1", None));
    w.click("new-session-text");
    w.type_text("water the basil");
    w
}

fn send(w: &mut Window) {
    w.click("send");
    w.serve();
}

fn count(server: &Server, line: &str) -> usize {
    server.writes().iter().filter(|l| *l == line).count()
}

/// The draft is as it was, and says why.
fn kept(w: &Window, why: &str) {
    assert_eq!(w.rt.state.active_page, ActivePage::NewSession);
    assert_eq!(w.rt.state.draft_text().text, "water the basil");
    assert_eq!(w.rt.state.draft_model().as_deref(), Some("acme/swift"));
    assert!(w.shows("new-session-failed"));
    assert!(w.messages().is_empty());
    let said = w.rt.state.new_sessions.failed.values().next().unwrap();
    assert!(said.contains(why), "{said}");
}

const CREATE: &str = "POST /api/workspaces/w1/sessions";

#[test]
fn a_refused_creation_keeps_the_draft() {
    let server = Server::start();
    server.refuse(CREATE, "the folder is gone");
    let mut w = draft(&server);
    send(&mut w);
    kept(&w, "Could not start the session: the folder is gone");
    send(&mut w);
    assert_eq!(count(&server, CREATE), 2);
    assert_eq!(w.messages().len(), 1);
}

#[test]
fn a_session_that_cannot_be_read_is_used_again() {
    let server = Server::start();
    server.refuse("GET /api/sessions/made", "not now");
    let mut w = draft(&server);
    send(&mut w);
    kept(&w, "not now");
    send(&mut w);
    assert_eq!(count(&server, CREATE), 1);
    assert_eq!(w.messages().len(), 1);
}

#[test]
fn a_refused_model_keeps_the_draft_and_the_session() {
    let server = Server::start();
    server.once(
        "GET /api/sessions/made",
        200,
        session_json("made", Some("w1"), None),
    );
    server.refuse("PATCH /api/sessions/made", "no such model");
    let mut w = draft(&server);
    send(&mut w);
    kept(&w, "no such model");
    send(&mut w);
    assert_eq!(count(&server, CREATE), 1);
    assert_eq!(w.messages().len(), 1);
}

#[test]
fn a_message_that_cannot_go_is_retried_into_the_same_session() {
    let server = Server::start();
    let mut w = draft(&server);
    w.click("send");
    // The connection breaks while the session is made.
    w.update(|s| s.online = false);
    w.serve();
    kept(&w, "Not connected");
    w.update(|s| s.online = true);
    send(&mut w);
    assert_eq!(count(&server, CREATE), 1);
    assert_eq!(
        w.messages(),
        [("made".to_owned(), "water the basil".to_owned())]
    );
    assert_eq!(w.rt.state.chat_id().as_deref(), Some("made"));
}

#[test]
fn leaving_while_it_is_made_sends_without_coming_back() {
    let server = Server::start();
    let mut w = draft(&server);
    w.click("send");
    w.update(|s| s.open_listed("old"));
    w.serve();
    assert_eq!(w.rt.state.chat_id().as_deref(), Some("old"));
    assert_eq!(
        w.messages(),
        [("made".to_owned(), "water the basil".to_owned())]
    );
    w.update(|s| s.open_draft_in_workspace("w1", None));
    assert_eq!(w.rt.state.draft_text().text, "");
}

#[test]
fn a_reply_after_a_server_switch_touches_nothing() {
    let server = Server::start();
    let mut w = draft(&server);
    w.click("send");
    let request = w.rx.try_recv().expect("the creation");
    let reply = mahcode_app::loader::fetch(&w.source, request).expect("reply");
    // What a switch does to a server's state.
    w.update(|s| {
        let other = mahcode_app::model::servers::Server {
            id: "b".to_owned(),
            name: "other".to_owned(),
            base_url: "http://127.0.0.1:9".to_owned(),
            ..Default::default()
        };
        s.servers.servers.push(other);
        s.switch_server("b");
    });
    w.update(|s| s.apply(reply));
    w.serve();
    assert!(w.messages().is_empty());
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert!(w.rt.state.overview.store.session("made").is_none());
    assert!(w.rt.state.new_sessions.pending.is_empty());
}

#[test]
fn an_event_before_the_reply_makes_no_second_row() {
    let server = Server::start();
    let mut w = draft(&server);
    w.click("send");
    w.update(|s| {
        let early = serde_json::from_value(session_json("made", Some("w1"), None)).unwrap();
        s.overview.store.upsert_session(early);
    });
    w.serve();
    let rows = w.rt.state.overview.store.sessions().data.unwrap();
    assert_eq!(rows.iter().filter(|r| r.id == "made").count(), 1);
}
