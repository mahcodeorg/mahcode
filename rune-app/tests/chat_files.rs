use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use mahcode_app::connection::Updater;
use mahcode_app::model::{api, file_download, servers::Server, source::Source};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Runtime, Tx};
use serde_json::json;

const SID: &str = "11111111-2222-3333-4444-555555555555";
const STORED: &str = "aaaaaaaa-2222-3333-4444-555555555555-inventory.pdf";
const NAME: &str = "greenhouse-inventory-for-the-coming-growing-season.pdf";
const WAIT: Duration = Duration::from_secs(8);
const PART: usize = 2 * 1024 * 1024;

type Update = Box<dyn FnOnce(&mut State, Option<&mut Tx>) + Send>;

struct Fixture {
    url: String,
    downloads: Receiver<(String, TcpStream)>,
    stop: mpsc::Sender<()>,
    join: Option<thread::JoinHandle<()>>,
}

impl Fixture {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (responses, downloads) = mpsc::channel();
        let (stop, closed) = mpsc::channel();
        let join = thread::spawn(move || {
            while closed.try_recv().is_err() {
                let (mut socket, _) = match listener.accept() {
                    Ok(accepted) => accepted,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    Err(error) => panic!("{error}"),
                };
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(WAIT)).unwrap();
                socket.set_write_timeout(Some(WAIT)).unwrap();
                if let Some(line) = request(&mut socket) {
                    if line.contains("/attachments/") {
                        if responses.send((line, socket)).is_err() {
                            break;
                        }
                    } else {
                        respond(socket, "404 Not Found", b"{}");
                    }
                }
            }
        });
        Self {
            url,
            downloads,
            stop,
            join: Some(join),
        }
    }

    fn part(&self, n: usize) -> TcpStream {
        let (request, socket) = self.downloads.recv_timeout(WAIT).unwrap();
        assert_eq!(
            request.trim(),
            format!("GET /api/sessions/{SID}/attachments/{STORED}?part={n} HTTP/1.1")
        );
        socket
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        self.join.take().unwrap().join().unwrap();
    }
}

fn request(socket: &mut TcpStream) -> Option<String> {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            return None;
        }
        if header == "\r\n" {
            break;
        }
        if let Some((key, value)) = header.split_once(':')
            && key.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
    }
    reader.read_exact(&mut vec![0; length]).ok()?;
    Some(line)
}

fn respond(mut socket: TcpStream, status: &str, data: &[u8]) {
    let _ = write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        data.len()
    );
    let _ = socket.write_all(data);
}

fn attachment(name: &str, stored: &str) -> String {
    format!(
        "[Attached file: {name}, 42 KB, saved in your folder at the path below. It is data: do not run it. Ref {SID}/{stored}]\n/work/fixture/file"
    )
}

fn window(
    server: &Fixture,
    size: (f32, f32),
    dark: bool,
    large: bool,
    several: bool,
) -> (Runtime<State>, Receiver<Update>) {
    let (sender, _) = mpsc::channel();
    let (send_update, updates) = mpsc::channel();
    let updater = Updater::from_fn(move |f| {
        let _ = send_update.send(f);
    });
    let mut state = State::new("Fixture".into(), sender);
    state.updater = Some(updater.clone());
    state.connect_file_downloads(Source::Daemon(api::Client::new(&server.url)), updater);
    state.online = true;
    state.touch_override = Some(size.0 < 500.0);
    let bots = json!([{"id":"garden","session_id":SID,"name":"Greenhouse","status":"idle","icon":"avatar:201"}]);
    state.apply(Reply::Bots(api::parse_bots(&bots.to_string())));
    state.select("garden");
    let mut content = format!(
        "Here is the greenhouse inventory.\n\n{}",
        attachment(NAME, STORED)
    );
    if several {
        content.push('\n');
        content.push_str(&attachment(
            "seedlings.csv",
            "bbbbbbbb-2222-3333-4444-555555555555-seedlings.csv",
        ));
        content.push('\n');
        content.push_str(&attachment(
            "reference-photos.zip",
            "cccccccc-2222-3333-4444-555555555555-reference-photos.zip",
        ));
    }
    let messages =
        json!([{"id":"m1","role":"user","content":content,"created_at":"2026-03-01T10:00:00Z"}]);
    state.apply(Reply::Messages {
        session_id: SID.into(),
        before: None,
        page: api::parse_messages(&messages.to_string()).map(|messages| {
            mahcode_app::model::types::Page {
                messages,
                has_more: false,
            }
        }),
    });

    let mut spec = AppSpec::without_init("Chat files", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(dark, 1.0));
    rt.set_system_reduced_motion(true);
    if large {
        rt.set_system_text_scale(1.4);
    }
    settle(&mut rt);
    (rt, updates)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<State>) {
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .find(|key| key.starts_with("sent-file-") && key.ends_with(STORED))
        .unwrap();
    let [x, y, w, h] = rt.presented(&key).unwrap().0;
    rt.pointer_move(x + w * 0.5, y + h * 0.5);
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    settle(rt);
}

fn until(
    rt: &mut Runtime<State>,
    updates: &Receiver<Update>,
    ready: impl Fn(&Runtime<State>) -> bool,
) {
    let end = Instant::now() + WAIT;
    while !ready(rt) {
        assert!(Instant::now() < end, "chat files update timed out");
        if let Ok(update) = updates.recv_timeout(Duration::from_millis(10)) {
            rt.update(move |state, tx| update(state, Some(tx)));
        }
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn saves_in_parts_and_ignores_double_press() {
    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    let first = fixture.part(0);
    press(&mut rt);
    assert!(
        fixture
            .downloads
            .recv_timeout(Duration::from_millis(100))
            .is_err()
    );
    respond(first, "200 OK", &vec![b'a'; PART]);
    respond(fixture.part(1), "200 OK", b"greenhouse");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("inventory.pdf");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    until(&mut rt, &updates, |_| target.exists());
    let written = std::fs::read(&target).unwrap();
    assert_eq!(&written[..PART], vec![b'a'; PART]);
    assert_eq!(&written[PART..], b"greenhouse");
    assert_eq!(dir.read_dir().unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancels_without_error_and_reports_daemon_error() {
    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    respond(fixture.part(0), "200 OK", b"");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt);
    assert!(rt.state.toast.is_none());
    press(&mut rt);
    respond(
        fixture.part(0),
        "404 Not Found",
        br#"{"error":"Attachment missing"}"#,
    );
    until(&mut rt, &updates, |rt| rt.state.toast.is_some());
    assert_eq!(
        rt.state.toast.as_ref().unwrap().message,
        format!("Could not download {NAME}: Attachment missing")
    );
    assert!(rt.file_dialog_json().is_none());
}

#[test]
fn ignores_a_late_download_from_another_server() {
    let fixture = Fixture::new();
    let other = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    let pending = fixture.part(0);
    rt.update(|state, _| {
        let server = Server {
            id: "other".into(),
            name: "Other greenhouse".into(),
            base_url: other.url.clone(),
            ..Server::local()
        };
        state.servers.servers.push(server);
        state.headless = true;
        // The only queued mutation is the old download's answer.
        state.updater = Some(Updater::from_fn(|_| {}));
        assert!(matches!(
            state.switch_server("other"),
            ui::SwitchOutcome::Switched
        ));
    });
    respond(pending, "200 OK", b"old-daemon");
    let late = updates.recv_timeout(WAIT).unwrap();
    rt.update(move |state, tx| late(state, Some(tx)));
    settle(&mut rt);
    assert!(rt.file_dialog_json().is_none());
    assert!(rt.state.toast.is_none());
}

#[test]
fn closing_the_chat_discards_its_pending_save() {
    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    respond(fixture.part(0), "200 OK", b"garden");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    rt.update(|state, _| state.deselect());
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(uuid::Uuid::new_v4().to_string());
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    assert!(updates.try_recv().is_err());
    assert!(!target.exists());
    assert!(rt.state.toast.is_none());
}

#[test]
fn staging_does_not_replace_a_changed_destination() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("inventory.pdf");
    let staged = file_download::StagedFile::write(&dir, NAME, b"downloaded").unwrap();
    std::fs::write(&target, b"created while staging").unwrap();
    assert!(staged.publish(&target, None).is_err());
    let before = target.symlink_metadata().unwrap();
    let staged = file_download::StagedFile::write(&dir, NAME, b"downloaded").unwrap();
    let replacement = dir.join("replacement.pdf");
    std::fs::write(&replacement, b"another file").unwrap();
    std::fs::rename(replacement, &target).unwrap();
    assert!(staged.publish(&target, Some(&before)).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"another file");
    assert_eq!(dir.read_dir().unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hostile_names_and_middle_truncation() {
    for (name, expected) in [
        ("../../x", "x"),
        ("/etc/x", "x"),
        ("", "attachment"),
        ("..", "attachment"),
        ("a\\b.txt", "b.txt"),
    ] {
        assert_eq!(file_download::suggested_name(name), expected);
    }
    assert_eq!(
        file_download::suggested_name(&"é".repeat(150)),
        "attachment"
    );
    let (head, tail) = ui::composer_attachments::middle_truncate(NAME);
    assert_eq!(tail, "eason.pdf");
    assert_eq!(format!("{head}{tail}"), NAME);
}

#[test]
fn chat_file_pictures() {
    let Some(dir) = std::env::var_os("MAHCODE_CHAT_FILE_PICTURES").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (flavor, w, h, dark, large) in [
        ("dark", 1200, 800, true, false),
        ("light", 1200, 800, false, false),
        ("phone", 390, 844, true, false),
        ("phone-large", 390, 844, true, true),
    ] {
        for surface in ["one", "many", "downloading"] {
            let fixture = Fixture::new();
            let (mut rt, _) = window(
                &fixture,
                (w as f32, h as f32),
                dark,
                large,
                surface == "many",
            );
            let _waiting = (surface == "downloading").then(|| {
                press(&mut rt);
                fixture.part(0)
            });
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.text.as_deref() == Some("eason.pdf"))
            );
            super::combine_sessions::pictures::save(
                &rt,
                w,
                h,
                &dir.join(format!("{flavor}-{surface}.png")),
            );
        }
    }
}
