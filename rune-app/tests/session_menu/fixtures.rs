use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::{
    loader,
    model::{
        overview::types::Session,
        sidebar::{
            api::{Data, Want},
            types::{Project, Workspace, WorkspaceKind},
        },
        source::Source,
    },
    ui::{self, Request, State},
};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

pub(super) const WIDE: (f32, f32) = (1200.0, 820.0);
pub(super) const PHONE: (f32, f32) = (390.0, 844.0);

#[derive(Clone, Debug)]
pub(super) struct RecordedReq {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) body: String,
}

pub(super) struct FixtureServer {
    pub(super) base_url: String,
    requests: Arc<Mutex<Vec<RecordedReq>>>,
    shutdown: Arc<Mutex<bool>>,
}

impl FixtureServer {
    pub(super) fn start(responses: Vec<(u16, String)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking listener");
        let addr = listener.local_addr().expect("local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let responses = Arc::new(Mutex::new(VecDeque::from(responses)));
        let shutdown = Arc::new(Mutex::new(false));

        let reqs_bg = Arc::clone(&requests);
        let resps_bg = Arc::clone(&responses);
        let stop_bg = Arc::clone(&shutdown);

        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if *stop_bg.lock().unwrap() {
                    break;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        if let Some(req) = read_http_request(&mut stream) {
                            reqs_bg.lock().unwrap().push(req);
                            let (status, body) = resps_bg
                                .lock()
                                .unwrap()
                                .pop_front()
                                .unwrap_or((200, "{}".to_owned()));
                            let reason = if status < 300 { "OK" } else { "Error" };
                            let reply = format!(
                                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(reply.as_bytes());
                            let _ = stream.flush();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            requests,
            shutdown,
        }
    }

    pub(super) fn take_requests(&self) -> Vec<RecordedReq> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        *self.shutdown.lock().unwrap() = true;
    }
}

fn read_http_request(stream: &mut std::net::TcpStream) -> Option<RecordedReq> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let content_len: usize = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);

    let body_start = header_end + 4;
    while buf.len() < body_start + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[body_start..buf.len().min(body_start + content_len)])
        .to_string();
    Some(RecordedReq { method, path, body })
}

pub(super) fn session(id: &str, title: &str, ws_id: &str) -> Session {
    Session {
        id: id.to_owned(),
        title: Some(title.to_owned()),
        status: "idle".to_owned(),
        project_id: "p1".to_owned(),
        workspace_id: Some(ws_id.to_owned()),
        created_at: "2026-12-01T00:00:00Z".to_owned(),
        updated_at: "2026-12-30T10:00:00Z".to_owned(),
        ..Default::default()
    }
}

pub(super) fn setup_state(
    sessions: Vec<Session>,
    workspaces: Vec<Workspace>,
    base_url: &str,
) -> (State, mpsc::Receiver<Request>) {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new(base_url.to_owned(), tx);
    state.bots_loaded = true;
    state.sidebar.store.projects_loaded = true;
    state.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(vec![Project {
            id: "p1".to_owned(),
            name: "greenhouse".to_owned(),
            path: "/work/greenhouse".to_owned(),
            ..Default::default()
        }])),
    );
    state.apply_sidebar(
        &Want::Workspaces("p1".to_owned()),
        Ok(Data::Workspaces(workspaces)),
    );
    state.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
    state.sidebar.store.ui_state_loaded = true;
    (state, rx)
}

pub(super) fn two_workspaces() -> Vec<Workspace> {
    vec![
        Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "greenhouse".to_owned(),
            ..Default::default()
        },
        Workspace {
            id: "w2".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Managed,
            name: "feat-branch".to_owned(),
            ..Default::default()
        },
    ]
}

pub(super) fn run_one_request(source: &Source, rx: &mpsc::Receiver<Request>, state: &mut State) {
    let req = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("expected request");
    let reply = loader::fetch(source, req).expect("loader reply");
    state.apply(reply);
}

pub(super) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

pub(super) fn harness(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut spec = AppSpec::without_init("test", size, ui::view);
    spec.poll = Some(ui::poll);
    let env = Env::new(true, 1.0);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, env);
    settle(&mut rt);
    rt
}

pub(super) fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

pub(super) fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

pub(super) fn key_ev(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

pub(super) fn pump_requests(
    rt: &mut Runtime<State>,
    rx: &mpsc::Receiver<Request>,
    source: &Source,
) {
    while let Ok(req) = rx.try_recv() {
        if let Some(reply) = loader::fetch(source, req) {
            rt.update(|st, _| st.apply(reply));
        }
    }
    settle(rt);
}
