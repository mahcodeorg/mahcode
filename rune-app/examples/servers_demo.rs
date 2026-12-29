//! Temporary visual demo for servers step 2b.
//!
//! Run with:
//! `unset DISPLAY WAYLAND_DISPLAY && capped cargo run --example servers_demo -- --scene bar|menu|manage|form|edit|refused|offline --snap OUT.png --settle --size WxH --theme dark|light`

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::auth::AuthState;
use mahcode_app::model::probes::Probe;
use mahcode_app::model::servers::Server;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec};
use serde_json::{Value, json};

fn fixtures(scene: &str) -> Source {
    let dir = PathBuf::from(".tmp/rune-app/servers-demo").join(scene);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([{
        "id": "b1",
        "session_id": "s1",
        "name": "Gardener",
        "description": "Looks after plants and herbs",
        "icon": "avatar:201",
        "status": "idle"
    }]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let msgs = json!([
        {"id": "m1", "role": "user", "content": "Check the greenhouse sensors.", "created_at": "2026-03-01T10:00:00Z"},
        {"id": "m2", "role": "assistant", "content": "All readings look steady today.", "created_at": "2026-03-01T10:01:00Z"}
    ]);
    std::fs::write(dir.join("m_s1.json"), msgs.to_string()).unwrap();
    Source::Fixtures(dir)
}

fn direct_server(id: &str, name: &str, url: &str, has_token: bool) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token,
        remember_token: has_token,
        extra: BTreeMap::new(),
    }
}

fn relay_server(id: &str, name: &str, url: &str) -> Server {
    let mut extra = BTreeMap::new();
    extra.insert("kind".into(), Value::String("relay".into()));
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: true,
        remember_token: true,
        extra,
    }
}

fn parse_scene() -> String {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--scene"
            && let Some(val) = args.next()
        {
            return val;
        }
        if let Some(val) = arg.strip_prefix("--scene=") {
            return val.to_owned();
        }
    }
    std::env::var("SNAP_SCENE").unwrap_or_else(|_| "bar".into())
}

fn make_state(scene: &str) -> State {
    let source = fixtures(scene);
    let (send, requests) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.servers.servers = vec![
        direct_server("s1", "Local", "http://127.0.0.1:4040", false),
        direct_server("s2", "Workstation", "https://workstation.example", true),
        relay_server("s3", "Office Mac (via relay)", "https://office.example"),
    ];
    state.servers.selected = Some("s1".into());
    state.active_server_id = Some("s1".into());
    state.online = true;
    state.probes.insert("s2".into(), Probe::Ok);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);

    match scene {
        "menu" => {
            state.servers_ui.menu_open = true;
        }
        "manage" => {
            state.servers_ui.manage_open = true;
            state.server_error = Some(("s2".into(), "Could not reach host.".into()));
        }
        "form" => {
            state.open_add_server_form(false);
        }
        "edit" => {
            state.open_edit_server_form("s2", None, false);
        }
        "refused" => {
            state.auth = AuthState::TokenRejected;
        }
        "offline" => {
            state.bots_loaded = false;
            state.bots_error = Some("Connection refused".into());
            state.online = false;
        }
        _ => {}
    }
    state
}

fn main() {
    let scene = parse_scene();
    let state = make_state(&scene);
    let mut spec = AppSpec::without_init("servers-demo", (1200.0, 760.0), ui::view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || state)
        .app_id("mahcode-servers-demo")
        .run();
}
