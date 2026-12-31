//! Headless Runtime tests for the waiting-on-sessions banner above the message box.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State, overview};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

fn open_with_sessions(name: &str, bot_status: &str, sessions: Value) -> Runtime<State> {
    open_with_sessions_and_messages(name, bot_status, sessions, json!([]))
}

fn open_with_sessions_and_messages(
    name: &str,
    bot_status: &str,
    sessions: Value,
    messages: Value,
) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {
            "id": "b1",
            "session_id": "s1",
            "name": "Warden",
            "description": "Tends the garden",
            "icon": "avatar:201",
            "status": bot_status
        }
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
    std::fs::write(dir.join("sessions.json"), sessions.to_string()).unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let (cmd_tx, commands) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.overview.connect(cmd_tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    overview::serve_pending(&mut state, &commands, &source);
    let mut spec = AppSpec::without_init("waiting_banner", (1500.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1500.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    overview::serve_pending(&mut rt.state, &commands, &source);
    rt.frame(1.0 / 60.0);
    rt
}

fn session(id: &str, title: &str, status: &str) -> Value {
    json!({
        "id": id,
        "title": title,
        "owner_session_id": "s1",
        "status": status,
        "updated_at": "2026-03-01T10:00:00Z",
        "last_message_at": "2026-03-01T10:00:00Z"
    })
}

fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.presented(key)
        .map(|(r, _)| [r[0], r[1], r[2], r[3]])
        .filter(|r| r[0].is_finite() && r[2] > 0.0 && r[3] > 0.0)
}

fn a11y(rt: &Runtime<State>) -> String {
    format!("{:?}", rt.accessibility_tree())
}

#[test]
fn one_running_session_shows_the_text_and_its_button() {
    let rt = open_with_sessions(
        "waiting_one",
        "idle",
        json!([session("ms1", "Prune the espalier", "running")]),
    );
    let tree = a11y(&rt);
    assert!(
        tree.contains("Waiting on 1 managed session…"),
        "expected the banner label, got:\n{tree}"
    );
    assert!(
        tree.contains("Open Prune the espalier"),
        "expected the session button, got:\n{tree}"
    );
    assert!(rect(&rt, "waiting-session-ms1").is_some());
    assert!(!tree.contains("Show"));
}

#[test]
fn two_running_sessions_show_both_buttons() {
    let rt = open_with_sessions(
        "waiting_two",
        "idle",
        json!([
            session("ms1", "Prune the espalier", "running"),
            session("ms2", "Rake the gravel", "running"),
        ]),
    );
    let tree = a11y(&rt);
    assert!(
        tree.contains("Waiting on 2 managed sessions…"),
        "expected the two-session label, got:\n{tree}"
    );
    assert!(rect(&rt, "waiting-session-ms1").is_some());
    assert!(rect(&rt, "waiting-session-ms2").is_some());
    assert!(tree.contains("Open Rake the gravel"));
    assert!(!tree.contains("waiting-s1-toggle"));
}

#[test]
fn four_running_sessions_fold_behind_show_and_hide() {
    let mut rt = open_with_sessions(
        "waiting_four",
        "idle",
        json!([
            session("ms1", "Prune the espalier", "running"),
            session("ms2", "Rake the gravel", "running"),
            session("ms3", "Oil the shears", "running"),
            session("ms4", "Water the ferns", "running"),
        ]),
    );
    let tree = a11y(&rt);
    assert!(tree.contains("Waiting on 4 managed sessions…"), "{tree}");
    for id in ["ms1", "ms2", "ms3", "ms4"] {
        assert!(
            rect(&rt, &format!("waiting-session-{id}")).is_none(),
            "{id} should be folded away"
        );
    }
    assert!(rect(&rt, "waiting-s1-toggle").is_some());
    assert!(tree.contains("Show"));

    rt.click("waiting-s1-toggle");
    rt.frame(1.0 / 60.0);
    let open_tree = a11y(&rt);
    assert!(open_tree.contains("Hide"));
    for id in ["ms1", "ms2", "ms3", "ms4"] {
        assert!(
            rect(&rt, &format!("waiting-session-{id}")).is_some(),
            "{id} should be shown after Show"
        );
        assert!(open_tree.contains(&format!("waiting-session-{id}")));
    }
    assert!(open_tree.contains("Open Water the ferns"));

    rt.click("waiting-s1-toggle");
    rt.frame(1.0 / 60.0);
    let closed_tree = a11y(&rt);
    assert!(closed_tree.contains("Show"));
    for id in ["ms1", "ms2", "ms3", "ms4"] {
        assert!(
            !closed_tree.contains(&format!("waiting-session-{id}")),
            "{id} should be folded again after Hide"
        );
    }
    assert!(!closed_tree.contains("Open Prune the espalier"));
}

#[test]
fn banner_stays_steady_while_bot_is_active_or_sending() {
    let mut rt = open_with_sessions_and_messages(
        "waiting_bot_running",
        "idle",
        json!([session("ms1", "Prune the espalier", "running")]),
        json!([{
            "id": "m1",
            "role": "user",
            "content": "Check on the garden.",
            "created_at": "2026-03-01T10:00:00Z"
        }]),
    );
    let idle_rect = rect(&rt, "waiting-banner").expect("banner visible while idle");
    assert!(a11y(&rt).contains("Waiting on 1 managed session…"));
    assert!(rect(&rt, "activity-line").is_none());

    // Simulate sending a message (`awaiting_status` set while bot status is still idle).
    rt.update(|state, _| {
        state.chats.get_mut("s1").unwrap().awaiting_status = Some(None);
    });
    rt.frame(1.0 / 60.0);
    let sending_rect = rect(&rt, "waiting-banner").expect("banner stays visible on send");
    let sending_tree = a11y(&rt);
    assert!(
        sending_tree.contains("1 managed session running…"),
        "expected active label while awaiting status, got:\n{sending_tree}"
    );
    assert!(!sending_tree.contains("Waiting on"), "{sending_tree}");
    assert_eq!(sending_rect, idle_rect, "banner must not shift on send");
    let sending_activity = rect(&rt, "activity-line").expect("activity-line visible on send");
    assert!(
        sending_activity[1] + sending_activity[3] <= sending_rect[1],
        "activity-line ({sending_activity:?}) must sit above banner ({sending_rect:?})"
    );

    // Transition to the parent bot actively running.
    rt.update(|state, _| {
        let chat = state.chats.get_mut("s1").unwrap();
        chat.awaiting_status = None;
        state.bots[0].status = "running".into();
    });
    rt.frame(1.0 / 60.0);
    let running_rect = rect(&rt, "waiting-banner").expect("banner stays visible while running");
    let running_tree = a11y(&rt);
    assert!(
        running_tree.contains("1 managed session running…"),
        "expected active label while running, got:\n{running_tree}"
    );
    assert!(!running_tree.contains("Waiting on"), "{running_tree}");
    assert_eq!(
        running_rect, idle_rect,
        "banner must not shift while running"
    );
    let running_activity = rect(&rt, "activity-line").expect("activity-line visible while running");
    assert!(
        running_activity[1] + running_activity[3] <= running_rect[1],
        "activity-line ({running_activity:?}) must sit above banner ({running_rect:?})"
    );

    // Plural label when multiple managed sessions are running.
    let second = Session {
        id: "ms2".into(),
        owner_session_id: Some("s1".into()),
        title: Some("Rake the gravel".into()),
        status: "running".into(),
        ..Session::default()
    };
    let first = Session {
        id: "ms1".into(),
        owner_session_id: Some("s1".into()),
        title: Some("Prune the espalier".into()),
        status: "running".into(),
        ..Session::default()
    };
    rt.update(|state, _| {
        state.apply_overview(Message::Fetched(
            Want::Sessions,
            Ok(Data::Sessions(vec![first, second])),
        ));
    });
    rt.frame(1.0 / 60.0);
    let plural_tree = a11y(&rt);
    assert!(
        plural_tree.contains("2 managed sessions running…"),
        "expected plural active label while running, got:\n{plural_tree}"
    );
}

#[test]
fn finished_or_archived_sessions_show_no_banner() {
    let mut archived = session("ms3", "Folded sails", "running");
    archived["archived_at"] = json!("2026-03-01T10:05:00Z");
    let rt = open_with_sessions(
        "waiting_none_running",
        "idle",
        json!([
            session("ms1", "Prune the espalier", "completed"),
            session("ms2", "Rake the gravel", "idle"),
            archived,
        ]),
    );
    let tree = a11y(&rt);
    assert!(!tree.contains("Waiting on"), "{tree}");
    assert!(rect(&rt, "waiting-banner").is_none());
}

#[test]
fn pressing_a_session_button_opens_it() {
    let mut rt = open_with_sessions(
        "waiting_open",
        "idle",
        json!([
            session("ms1", "Prune the espalier", "running"),
            session("ms2", "Rake the gravel", "running"),
        ]),
    );
    assert!(rt.state.managed_session_id().is_none());
    rt.click("waiting-session-ms2");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.managed_session_id(), Some("ms2"));
}

#[test]
fn the_banner_never_draws_a_layer() {
    let mut rt = open_with_sessions(
        "waiting_layers",
        "idle",
        json!([session("ms1", "Prune the espalier", "running")]),
    );
    for step in 0..30 {
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.has_layer_effects_in_chunks(),
            "step {step}: something on screen draws a layer"
        );
    }
    assert!(rect(&rt, "waiting-banner").is_some());
}

#[test]
fn the_chat_stays_at_its_end_when_the_banner_appears() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("waiting_scroll_anchor");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1",
        "session_id": "s1",
        "name": "Warden",
        "description": "Tends the garden",
        "icon": "avatar:204",
        "status": "idle"
    }]);
    let mut messages = Vec::new();
    for i in 0..30 {
        messages.push(json!({
            "id": format!("m{i}"),
            "role": if i % 2 == 0 { "user" } else { "assistant" },
            "content": format!("Message number {i} with enough text to keep the transcript tall."),
            "created_at": format!("2026-03-01T10:{i:02}:00Z")
        }));
    }
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        serde_json::to_string(&messages).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dir.join("sessions.json"),
        json!([session("ms1", "Prune the espalier", "completed")]).to_string(),
    )
    .unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let (cmd_tx, commands) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.overview.connect(cmd_tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    overview::serve_pending(&mut state, &commands, &source);
    let mut spec = AppSpec::without_init("waiting_scroll", (1500.0, 800.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1500.0, 800.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rect(&rt, "waiting-banner").is_none());
    assert!(rt.state.chats.get("s1").unwrap().at_bottom);

    let running = Session {
        id: "ms1".into(),
        owner_session_id: Some("s1".into()),
        title: Some("Prune the espalier".into()),
        status: "running".into(),
        ..Session::default()
    };
    rt.update(|state, _| {
        state.apply_overview(Message::Fetched(
            Want::Sessions,
            Ok(Data::Sessions(vec![running])),
        ));
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rect(&rt, "waiting-banner").is_some());
    assert!(
        rt.state.chats.get("s1").unwrap().at_bottom,
        "the chat should stay at its end when the banner appears"
    );
}
