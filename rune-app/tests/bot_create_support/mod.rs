//! A fake daemon and a headless app for the bot dialog's create modes. Invented data only.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Bot;
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

pub const WIDE: (f32, f32) = (1200.0, 820.0);
pub const PHONE: (f32, f32) = (390.0, 780.0);

/// What the daemon does with a write.
#[derive(Clone, Copy, PartialEq)]
pub enum Answer {
    Create,
    Refuse,
    /// Closes the connection without a word.
    Drop,
}

/// Method, path and body of every write.
pub type Writes = Arc<Mutex<Vec<(String, String, Value)>>>;

pub struct Daemon {
    pub url: String,
    pub writes: Writes,
}

pub fn daemon(answer: Answer) -> Daemon {
    let writes: Writes = Arc::default();
    let seen = Arc::clone(&writes);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            serve_one(stream, answer, &seen);
        }
    });
    Daemon {
        url: format!("http://{addr}"),
        writes,
    }
}

fn serve_one(mut stream: TcpStream, answer: Answer, seen: &Writes) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut words = header.lines().next().unwrap_or("").split_whitespace();
    let method = words.next().unwrap_or("").to_owned();
    let path = words.next().unwrap_or("").to_owned();
    let length: usize = header
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buf.len() < header_end + length {
        match stream.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let (status, reply) = if method == "GET" {
        ("200 OK", permission_list().to_string())
    } else {
        let body: Value =
            serde_json::from_slice(&buf[header_end..header_end + length]).unwrap_or(Value::Null);
        seen.lock()
            .unwrap()
            .push((method, path.clone(), body.clone()));
        match answer {
            Answer::Drop => return,
            Answer::Refuse => (
                "422 Unprocessable Entity",
                json!({"error": "invalid_name", "message": "name already taken"}).to_string(),
            ),
            Answer::Create => ("201 Created", created(&path, &body["name"]).to_string()),
        }
    };
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .as_bytes(),
    );
}

fn created(path: &str, name: &Value) -> Value {
    let project = path
        .strip_prefix("/api/projects/")
        .and_then(|rest| rest.strip_suffix("/bots"));
    json!({
        "id": "b-new",
        "session_id": "s-new",
        "project_id": project.unwrap_or("p-home"),
        "kind": if project.is_some() { "project" } else { "personal" },
        "name": name,
        "icon": "avatar:200",
        "color": "purple",
        "created_at": 99,
    })
}

fn permission_list() -> Value {
    json!([
        {"key": "files", "label": "Files", "help": "Read and write files.", "default": true},
        {"key": "files_elsewhere", "label": "Files elsewhere", "help": "Outside its folder.",
         "default": false, "requires": "files"},
        {"key": "web", "label": "Web", "help": "Search the web.", "default": true}
    ])
}

pub fn bot(id: &str, project: &str, personal: bool) -> Bot {
    Bot {
        id: id.to_owned(),
        session_id: format!("s-{id}"),
        name: format!("Bot {id}"),
        icon: "avatar:202".to_owned(),
        color: "emerald".to_owned(),
        kind: if personal { "personal" } else { "project" }.to_owned(),
        created_at: 1,
        details: BotDetails {
            project_id: project.to_owned(),
            context_enabled: true,
            auto_compact_on_idle: true,
            quota_resume_enabled: Some(true),
            ..Default::default()
        },
        ..Bot::default()
    }
}

pub struct Harness {
    pub rt: Runtime<State>,
    pub asked: mpsc::Receiver<Request>,
    pub source: Source,
}

/// `projects` are ids, each with a primary workspace, named after the id.
pub fn app(url: &str, size: (f32, f32), projects: &[&str], bots: Vec<Bot>) -> Harness {
    let (tx, asked) = mpsc::channel();
    let source = Source::Daemon(Client::new(url));
    let mut state = State::new(url.to_owned(), tx);
    for id in projects {
        state.sidebar.store.projects.push(Project {
            id: (*id).to_owned(),
            name: format!("{id}-garden"),
            ..Project::default()
        });
        state.sidebar.store.workspaces.insert(
            (*id).to_owned(),
            vec![Workspace {
                id: format!("w-{id}"),
                project_id: (*id).to_owned(),
                kind: WorkspaceKind::Primary,
                name: "main".to_owned(),
                ..Workspace::default()
            }],
        );
    }
    state.sidebar.store.projects_loaded = true;
    state.apply(Reply::Bots(Ok(bots)));
    let spec = AppSpec::without_init("test", size, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    while asked.try_recv().is_ok() {}
    Harness { rt, asked, source }
}

pub fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

impl Harness {
    /// Scrolls the element into view and clicks it.
    pub fn click(&mut self, key: &str) {
        self.rt.update(|_, tx| tx.scroll_into_view(key));
        settle(&mut self.rt);
        self.rt.click(key);
        settle(&mut self.rt);
    }

    pub fn type_in(&mut self, key: &str, words: &str) {
        self.click(key);
        self.rt.ime(Ime::Commit(words.into()));
        settle(&mut self.rt);
    }

    pub fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt);
    }

    pub fn shown(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    /// Takes what was asked since the last look and returns the create requests,
    /// answering the permission reads as the loader would.
    pub fn requests(&mut self) -> Vec<Request> {
        let mut creates = Vec::new();
        while let Ok(request) = self.asked.try_recv() {
            match request {
                Request::CreateBot { .. } => creates.push(request),
                Request::Permissions { .. } => self.answer(request),
                _ => {}
            }
        }
        settle(&mut self.rt);
        creates
    }

    pub fn answer(&mut self, request: Request) {
        if let Some(reply) = loader::fetch(&self.source, request) {
            self.rt.update(|st, _| st.apply(reply));
            settle(&mut self.rt);
        }
    }

    /// Sends what waits to the daemon and applies the replies.
    pub fn serve(&mut self) {
        for request in self.requests() {
            self.answer(request);
        }
        self.requests();
    }

    pub fn open(&self) -> bool {
        self.rt.state.sidebar.bot_dialog.is_some()
    }
}
