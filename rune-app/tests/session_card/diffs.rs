use super::*;
use mahcode_app::model::session_card::file_diffs;
use mahcode_app::model::types::Message;

#[test]
fn file_diffs_skips_duplicate_call_ids_and_dialog_shows_total_stats() {
    let dup_msgs: Vec<Message> = serde_json::from_value(json!([
        reply(
            "a1",
            json!([call(
                "c1",
                "write",
                json!({"path": "garden/beds.md", "content": "one\ntwo\n"}),
                "ok",
                None
            ),])
        ),
        reply(
            "a2",
            json!([call(
                "c1",
                "write",
                json!({"path": "garden/beds.md", "content": "one\ntwo\n"}),
                "ok",
                None
            ),])
        ),
    ]))
    .unwrap();
    let diffs = file_diffs(&dup_msgs, "garden/beds.md");
    assert_eq!(
        diffs.len(),
        1,
        "file_diffs must skip repeated call ids just like summary"
    );

    let mut h = Harness::new("card-diff-total", WIDE);
    h.open("plain");
    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));
    let total = h.text("file-diff-total");
    assert!(
        total.contains("+2") && total.contains("−0"),
        "file diff dialog should show total +n −n beside path, got: {total:?}"
    );
}

#[test]
fn live_event_updates_open_card_counts() {
    use mahcode_app::model::socket::Incoming;
    use mahcode_app::model::wire::{Event, ServerMessage};

    let mut h = Harness::new("card-live-counts", WIDE);
    h.open("plain");
    assert!(h.text("session-card-changes").contains("+2"));

    h.rt.update(|s, _| {
        s.live(Incoming::Messages(vec![
            ServerMessage::Event(Event::ToolStarted {
                session_id: "plain".into(),
                message_id: "a2".into(),
                call_id: "c3".into(),
                tool_name: "write".into(),
                arguments: Some(json!({"path": "garden/beds.md", "content": "a\nb\nc\n"})),
            }),
            ServerMessage::Event(Event::ToolCompleted {
                session_id: "plain".into(),
                message_id: "a2".into(),
                call_id: "c3".into(),
                is_error: false,
                output: Some("ok".into()),
            }),
        ]));
    });
    h.serve();
    let after = h.text("session-card-changes");
    assert!(
        after.contains("+5"),
        "open card should recount on live message event, got: {after:?}"
    );
}
