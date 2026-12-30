//! Files attached to a draft, and what of a draft outlives the window.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::model::uploads::UploadCommand;
use mahcode_app::ui::Request;

#[test]
fn files_of_a_draft_go_up_under_the_new_session() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    let (tx, uploads) = std::sync::mpsc::channel();
    w.update(|s| {
        s.connect_uploads(tx);
        s.open_draft_in_workspace("w1", None);
        s.attach_pasted_image(vec![137, 80, 78, 71], [1, 1]);
    });
    assert_eq!(w.rt.state.attachments_of("new:w1").len(), 1);
    assert!(uploads.try_recv().is_err(), "nothing goes up before send");
    w.click("send");
    w.serve();
    match uploads.try_recv().expect("an upload") {
        UploadCommand::Start { session_id, .. } => assert_eq!(session_id, "made"),
        other => panic!("{other:?}"),
    }
    assert_eq!(w.rt.state.attachments_of("made").len(), 1);
    assert!(w.rt.state.attachments_of("new:w1").is_empty());
    assert!(w.messages().is_empty(), "the message waits for its file");
    for request in server.all() {
        assert!(!request.path.contains("new"), "{}", request.path);
    }
}

#[test]
fn a_refused_creation_keeps_the_file() {
    let server = Server::start();
    server.refuse("POST /api/workspaces/w1/sessions", "no");
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        s.open_draft_in_workspace("w1", None);
        s.attach_pasted_image(vec![137, 80, 78, 71], [1, 1]);
    });
    w.click("send");
    w.serve();
    assert_eq!(w.rt.state.attachments_of("new:w1").len(), 1);
}

#[test]
fn draft_text_and_model_are_saved_with_the_drafts() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        s.persists = true;
        s.open_draft_in_workspace("w1", None);
        s.change_model("acme/quill".to_owned());
    });
    w.click("new-session-text");
    w.type_text("tomorrow");
    let mut saved = None;
    while let Ok(request) = w.rx.try_recv() {
        if let Request::Save(next) = request {
            saved = Some(next);
        }
    }
    let saved = saved.expect("a save");
    assert_eq!(
        saved.drafts.get("new:w1").map(String::as_str),
        Some("tomorrow")
    );
    assert_eq!(saved.last_model.as_deref(), Some("acme/quill"));

    let (mut again, _rx) = state(&server);
    again.restore(saved);
    again.open_draft_in_workspace("w1", None);
    assert_eq!(again.draft_text().text, "tomorrow");
    assert_eq!(again.draft_model().as_deref(), Some("acme/quill"));
}
