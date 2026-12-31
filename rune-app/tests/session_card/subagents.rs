use super::*;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;

fn setup_bg_subagent(h: &mut Harness) {
    // Replace m_plain.json with a finished background subagent spawn call, and add bg-kid as running.
    if let Source::Fixtures(dir) = &h.source {
        let msgs = json!([
            {"id": "u1", "role": "user", "content": "Run scout.",
             "created_at": "2026-03-01T10:00:00Z"},
            reply("a1", json!([
                call("c-bg", "subagent",
                     json!({"agent": "scout", "description": "Check logs"}),
                     r#"{"status":"spawned","mode":"background","child_session_id":"bg-kid"}"#,
                     None),
            ])),
        ]);
        std::fs::write(dir.join("m_plain.json"), msgs.to_string()).unwrap();
    }
    h.rt.update(|state, _| {
        let mut sessions = state
            .overview
            .store
            .sessions()
            .data
            .unwrap_or_default()
            .to_vec();
        sessions.push(Session {
            id: "bg-kid".into(),
            parent_session_id: Some("plain".into()),
            title: Some("Scout".into()),
            status: "running".into(),
            ..Session::default()
        });
        state
            .overview
            .store
            .apply(&Want::Sessions, Ok(Data::Sessions(sessions)));
    });
}

#[test]
fn background_subagent_shows_in_phone_bar_card_and_pill() {
    let mut h = Harness::new("card-bg-phone", PHONE);
    setup_bg_subagent(&mut h);
    h.open("plain");

    assert_eq!(h.text("phone-status"), "Working · 1 agent");
    assert!(
        h.shows("overview-busy-dot"),
        "phone opener should show busy dot for running background subagent"
    );

    h.click("overview-toggle");
    assert!(
        h.text("session-card-subagents").contains("1 running"),
        "card subagents row should show 1 running, got: {}",
        h.text("session-card-subagents")
    );
    h.click("session-card-subagents");
    assert!(h.shows("session-card-agent-c-bg"));

    h.rt.update(|s, _| {
        use mahcode_app::model::{
            socket::Incoming,
            wire::{Event, ServerMessage},
        };
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::SessionStatusChanged {
                session_id: "bg-kid".into(),
                status: "idle".into(),
            },
        )]));
    });
    h.settle();
    assert!(!h.text("phone-status").contains("1 agent"));
    assert!(!h.text("session-card-subagents").contains("1 running"));
    let agent =
        h.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("session-card-agent-c-bg"))
            .unwrap();
    assert!(
        agent
            .label
            .as_deref()
            .is_some_and(|label| label.contains("Done"))
    );
    let chat = &h.rt.state.chats["plain"];
    assert_eq!(
        chat.resolved_subagents["c-bg"].status,
        mahcode_app::model::subagent::ChildStatus::Completed
    );
    assert!(chat.background_subagents.is_empty());

    // Also verify the collapsed pill on WIDE shows the working spinner.
    let mut wide = Harness::new("card-bg-wide", WIDE);
    setup_bg_subagent(&mut wide);
    wide.open("plain");
    wide.click("session-card-collapse");
    assert!(wide.shows("overview-toggle"));
    let all = wide.rt.elements();
    let toggle = all
        .iter()
        .find(|e| e.key.as_deref() == Some("overview-toggle"))
        .unwrap();
    let prefix = format!("{}/", toggle.path);
    let children = all.iter().filter(|e| e.path.starts_with(&prefix)).count();
    assert!(
        children >= 3,
        "collapsed pill should include the working spinner (children={children})"
    );
}

#[test]
fn collapsed_card_switch_to_loaded_chat_counts_running_subagent() {
    let mut h = Harness::new("card-collapsed-switch", WIDE);
    setup_bg_subagent(&mut h);
    h.open("plain");
    h.open("work");
    h.click("session-card-collapse");

    // Switch back to `plain` (already loaded in `chats`, no network reply needed).
    h.rt.update(|s, _| s.open_managed("plain"));
    h.settle();

    let all = h.rt.elements();
    let toggle = all
        .iter()
        .find(|e| e.key.as_deref() == Some("overview-toggle"))
        .unwrap();
    let prefix = format!("{}/", toggle.path);
    let children = all.iter().filter(|e| e.path.starts_with(&prefix)).count();
    assert!(
        children >= 3,
        "collapsed pill should show working spinner when switching to an already-loaded chat (children={children})"
    );
}
