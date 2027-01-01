#[path = "combine_sessions/disabled.rs"]
mod disabled;

#[path = "combine_sessions/review.rs"]
mod review;

#[path = "combine_sessions/pictures.rs"]
pub(crate) mod pictures;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::combine::Query;
use mahcode_app::model::overview::api::{Data, Want};
use mahcode_app::model::overview::types::Session;
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{ActivePage, Reply, Request, State};
use serde_json::{Value, json};

const ROUTE: &str = "/api/sessions/combine";

fn setup() -> (State, Receiver<Request>) {
    let (sender, receiver) = mpsc::channel();
    let mut state = State::new("combine fixture".into(), sender);
    use mahcode_app::model::sidebar::{api, types};
    state.apply_sidebar(
        &api::Want::Projects,
        Ok(api::Data::Projects(vec![types::Project {
            id: "garden".into(),
            name: "Greenhouse".into(),
            path: "/work/greenhouse".into(),
            ..Default::default()
        }])),
    );
    state.apply_sidebar(
        &api::Want::Workspaces("garden".into()),
        Ok(api::Data::Workspaces(vec![
            types::Workspace {
                id: "spring".into(),
                project_id: "garden".into(),
                name: "Spring".into(),
                ..Default::default()
            },
            types::Workspace {
                id: "summer".into(),
                project_id: "garden".into(),
                name: "Summer".into(),
                kind: types::WorkspaceKind::Managed,
                ..Default::default()
            },
        ])),
    );
    let session = |id: &str, title: &str, workspace: &str, private| Session {
        id: id.into(),
        project_id: "garden".into(),
        workspace_id: Some(workspace.into()),
        title: Some(title.into()),
        status: "idle".into(),
        private,
        ..Session::default()
    };
    state.apply_overview(Message::Fetched(
        Want::Sessions,
        Ok(Data::Sessions(vec![
            session("seed", "Seed the greenhouse", "spring", false),
            session("soil", "Private soil notes", "summer", true),
        ])),
    ));
    state.apply(Reply::Bots(Ok(Vec::new())));

    state.open_listed("seed");
    state
        .sidebar
        .session_selection
        .selected
        .extend(["seed".into(), "soil".into()]);
    (state, receiver)
}

fn job(status: &str, completed: usize) -> Value {
    json!({
        "job_id": "garden-job", "project_id": "garden",
        "session_ids": ["seed", "soil"], "total": 2, "completed": completed, "status": status
    })
}

fn event(state: &mut State, kind: &str, mut data: Value) {
    data["type"] = json!(kind);
    let event: Event = serde_json::from_value(data).unwrap();
    state.live(Incoming::Messages(vec![ServerMessage::Event(event)]));
}

fn updated(state: &mut State, data: Value) {
    event(state, "session_combine_updated", data);
}

fn request(receiver: &Receiver<Request>, predicate: impl Fn(&Query) -> bool) -> Request {
    receiver
        .try_iter()
        .find(|r| matches!(r, Request::Combine { query, .. } if predicate(query)))
        .expect("combine request")
}

fn response(request: Request, line: &str, code: &str, data: Value) -> (Reply, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let status = code.to_owned();
    let worker = thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(5);
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("fixture accept: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut first = String::new();
        assert_ne!(reader.read_line(&mut first).unwrap(), 0);
        let mut length = 0;
        loop {
            let mut header = String::new();
            assert_ne!(reader.read_line(&mut header).unwrap(), 0);
            if header == "\r\n" {
                break;
            }
            if let Some((key, value)) = header.split_once(':')
                && key.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let data = data.to_string();
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}", data.len()).unwrap();
        (first, body)
    });
    let reply = loader::fetch(&Source::Daemon(Client::new(&address)), request).unwrap();
    let (first, body) = worker.join().unwrap();
    assert_eq!(first, format!("{line} HTTP/1.1\r\n"));
    (reply, body)
}

#[test]
fn start_progress_and_cancel_use_daemon_routes_and_unlock_sources() {
    let (mut state, requests) = setup();
    state.open_combine_dialog();
    state.start_combine();
    let start = request(&requests, |q| matches!(q, Query::Start(_)));
    let (reply, body) = response(
        start,
        &format!("POST {ROUTE}"),
        "201 Created",
        job("summarizing", 0),
    );
    updated(&mut state, job("summarizing", 1));
    state.apply(reply);
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["session_ids"], json!(["seed", "soil"]));
    assert_eq!(payload["delete_sources"], true);
    assert_eq!(payload["save_memory"], true);
    assert!(
        payload.get("model").is_none(),
        "private utility selection belongs to the daemon"
    );
    assert!(state.session_locked("seed") && state.session_locked("soil"));
    assert_eq!(
        state.combine.job("seed").unwrap().label(false),
        "Summarizing 1/2…"
    );

    let mut screen = pictures::screen(state, (1200.0, 800.0), true);
    screen.click("combine-progress-cancel");
    let cancel = request(&requests, |q| matches!(q, Query::Cancel(_)));
    let (reply, _) = response(
        cancel,
        &format!("POST {ROUTE}/garden-job/cancel"),
        "200 OK",
        json!({"cancelled": true}),
    );
    screen.update(|s, _| s.apply(reply));
    assert!(!screen.state.session_locked("seed") && !screen.state.session_locked("soil"));
}

#[test]
fn too_few_sources_cannot_submit_and_a_start_refusal_stays_in_the_dialog() {
    let (mut state, requests) = setup();
    state.sidebar.session_selection.selected.remove("seed");
    assert_eq!(
        state.combine_eligibility(),
        Err("Select at least 2 sessions to combine")
    );
    state.open_combine_dialog();
    state.start_combine();
    assert!(
        !requests
            .try_iter()
            .any(|r| matches!(r, Request::Combine { .. }))
    );
    state
        .sidebar
        .session_selection
        .selected
        .insert("seed".into());
    state.open_combine_dialog();
    state.start_combine();
    let start = request(&requests, |q| matches!(q, Query::Start(_)));
    let (reply, _) = response(
        start,
        &format!("POST {ROUTE}"),
        "409 Conflict",
        json!({"error": "Choose a utility model first"}),
    );
    state.apply(reply);
    let screen = pictures::screen(state, (390.0, 844.0), true);
    assert!(screen.presented("combine-settings").is_some());
    assert!(!screen.state.session_locked("seed"));
}

#[test]
fn another_client_failure_can_be_resumed_and_reconnect_reconciles_the_list() {
    let (mut state, requests) = setup();
    state.live(Incoming::Up);
    let list = request(&requests, |q| *q == Query::List);
    let (reply, _) = response(list, &format!("GET {ROUTE}"), "200 OK", json!([]));
    let mut failed = job("failed", 1);
    failed["error"] = json!("Timeout while reading notes");
    updated(&mut state, failed);
    state.apply(reply);
    let mut screen = pictures::screen(state, (1200.0, 800.0), true);
    assert!(screen.presented("combine-failure").is_some());
    assert!(screen.presented("combine-jobs").is_some());
    screen.click("combine-failure-resume");
    let resume = request(&requests, |q| matches!(q, Query::Resume(_)));
    let (reply, _) = response(
        resume,
        &format!("POST {ROUTE}/garden-job/resume"),
        "200 OK",
        job("synthesizing", 2),
    );
    screen.update(|s, _| s.apply(reply));
    assert!(screen.state.session_locked("seed"));
    screen.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    let list = request(&requests, |q| *q == Query::List);
    let (reply, _) = response(list, &format!("GET {ROUTE}"), "200 OK", json!([]));
    screen.update(|s, _| s.apply(reply));
    assert!(!screen.state.session_locked("seed"));
}

#[test]
fn result_does_not_cover_another_page_and_can_be_opened_as_private() {
    let (mut state, requests) = setup();
    updated(&mut state, job("synthesizing", 2));
    state.active_page = ActivePage::Memories;
    let mut done = job("done", 2);
    done["target_session_id"] = json!("result");
    updated(&mut state, done);
    assert_eq!(state.active_page, ActivePage::Memories);
    assert_eq!(state.chat_id().as_deref(), Some("seed"));
    assert!(!state.session_locked("seed"));
    let mut screen = pictures::screen(state, (1200.0, 800.0), true);
    screen.click("combine-open-result");
    let target = request(&requests, |q| matches!(q, Query::Target(_)));
    let (reply, _) = response(
        target,
        "GET /api/sessions/result",
        "200 OK",
        json!({
            "id": "result", "project_id": "garden", "title": "Combined garden notes", "private": true
        }),
    );
    screen.update(|s, _| s.apply(reply));
    assert_eq!(screen.state.active_page, ActivePage::Chat);
    assert_eq!(screen.state.chat_id().as_deref(), Some("result"));
    assert!(
        !requests
            .try_iter()
            .any(|r| matches!(r, Request::Messages { session_id, .. } if session_id == "result"))
    );
}

#[test]
fn restart_restores_a_job_and_switch_clears_the_job_and_dialog() {
    use mahcode_app::model::servers::Server;
    let (mut state, requests) = setup();
    state.live(Incoming::Up);
    let list = request(&requests, |q| *q == Query::List);
    let (reply, _) = response(
        list,
        &format!("GET {ROUTE}"),
        "200 OK",
        json!([job("summarizing", 1)]),
    );
    state.open_combine_dialog();
    state.apply(reply);
    assert!(state.session_locked("seed"));
    state.servers.servers.push(Server {
        id: "other".into(),
        name: "Other fixture".into(),
        base_url: "http://127.0.0.1:1".into(),
        ..Server::default()
    });
    state.switch_server_anyway("other");
    assert!(!state.session_locked("seed"));
    assert!(!state.has_open_dialog());
}

#[test]
fn phone_row_menu_can_select_two_sessions_then_open_the_dialog() {
    use mahcode_app::ui::kit::MenuAnchor;
    let (mut state, _) = setup();
    state.sidebar.session_selection.selected.clear();
    let mut screen = pictures::screen(state, (390.0, 844.0), true);
    screen.update(|s, tx| {
        s.open_drawer(tx);
        s.open_session_menu("seed".into(), MenuAnchor::Point([30.0, 160.0]), None);
    });
    screen.frame(0.1);
    screen.click("sess-menu-item-select");
    assert!(
        screen
            .state
            .sidebar
            .session_selection
            .selected
            .contains("seed")
    );
    screen.update(|s, _| s.click_session_row("soil", &[], Default::default()));
    assert_eq!(screen.state.combine_eligibility(), Ok(()));
    screen.frame(0.1);
    screen.click("combine-selection");
    screen.frame(0.1);
    assert!(screen.presented("combine-dialog").is_some());
}

#[test]
fn completion_in_front_opens_the_result_only_if_the_source_stays_in_front() {
    for move_away in [false, true] {
        let (mut state, requests) = setup();
        let mut done = job("done", 2);
        done["target_session_id"] = json!("result");
        updated(&mut state, done);
        let target = request(&requests, |q| matches!(q, Query::Target(_)));
        if move_away {
            state.open_listed("soil");
        }
        let (reply, _) = response(
            target,
            "GET /api/sessions/result",
            "200 OK",
            json!({
                "id": "result", "project_id": "garden", "title": "Combined garden notes"
            }),
        );
        state.apply(reply);
        assert_eq!(
            state.chat_id().as_deref(),
            Some(if move_away { "soil" } else { "result" })
        );
    }
}
