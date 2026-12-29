//! Failing-first tests for the #217 attachment review fixes:
//! - typing and attaching during an upload (open chat and background chat)
//! - picture scaling (> 2048 px, > 10 MB, and pasted pictures)
//! - sequential upload per message (second of three failing stops before third)
//! - steer decided at send time when bot finishes during upload
//! - received > file size error without panic, retry without upload_tx fails

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use mahcode_app::model::api::Client;
use mahcode_app::model::composer_attachments::{
    AttachmentKind, MAX_DIMENSION, MAX_UPLOAD_BYTES, UploadPhase, add_pasted_image, add_paths,
};
use mahcode_app::model::source::Source;
use mahcode_app::model::uploads;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::State;
use rune::encode_png_rgba8;
use serde_json::{Value, json};

const SID_A: &str = "11111111-2222-3333-4444-555555555555";
const SID_B: &str = "22222222-3333-4444-5555-666666666666";

#[derive(Clone, Debug)]
struct RecordedReq {
    method: String,
    path: String,
    body: String,
}

#[derive(Clone)]
enum ServerMode {
    Ok,
    FailSecondFile,
    OversizeReceived,
}

struct FakeServer {
    base: String,
    log: Arc<Mutex<Vec<RecordedReq>>>,
    stop: Arc<Mutex<bool>>,
    handle: thread::JoinHandle<()>,
}

fn spawn_fake_server(mode: ServerMode) -> FakeServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let log = Arc::new(Mutex::new(Vec::<RecordedReq>::new()));
    let stop = Arc::new(Mutex::new(false));
    let log_c = Arc::clone(&log);
    let stop_c = Arc::clone(&stop);

    listener.set_nonblocking(true).ok();
    let handle = thread::spawn(move || {
        let mut upload_seq = 0usize;
        let mut file_names = std::collections::HashMap::<String, String>::new();

        while !*stop_c.lock().unwrap() {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(std::time::Duration::from_millis(5));
                continue;
            };
            stream.set_nonblocking(false).ok();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut header_end = None;
            while let Ok(n) = stream.read(&mut tmp) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    break;
                }
            }
            let Some(hend) = header_end else { continue };
            let head = String::from_utf8_lossy(&buf[..hend]).to_string();
            let mut lines = head.lines();
            let req_line = lines.next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("").to_owned();
            let path = parts.next().unwrap_or("").to_owned();
            let content_len = lines
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while buf.len() < hend + content_len {
                let Ok(n) = stream.read(&mut tmp) else { break };
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[hend..hend + content_len]).to_string();
            log_c.lock().unwrap().push(RecordedReq {
                method: method.clone(),
                path: path.clone(),
                body: body.clone(),
            });

            let (status, resp_body) = match (&mode, method.as_str()) {
                (ServerMode::FailSecondFile, "POST") if path.ends_with("/uploads") => {
                    upload_seq += 1;
                    if upload_seq == 2 {
                        (
                            "500 Internal Server Error",
                            json!({ "error": "second file rejected" }).to_string(),
                        )
                    } else {
                        let v: Value = serde_json::from_str(&body).unwrap_or_default();
                        let name = v["name"].as_str().unwrap_or("file.txt").to_owned();
                        let uid = format!("00000000-0000-0000-0000-{upload_seq:012}");
                        file_names.insert(uid.clone(), name);
                        (
                            "201 Created",
                            json!({ "upload_id": uid, "chunk_size": 1024 }).to_string(),
                        )
                    }
                }
                (_, "POST") if path.ends_with("/uploads") => {
                    upload_seq += 1;
                    let v: Value = serde_json::from_str(&body).unwrap_or_default();
                    let name = v["name"].as_str().unwrap_or("file.txt").to_owned();
                    let uid = format!("00000000-0000-0000-0000-{upload_seq:012}");
                    file_names.insert(uid.clone(), name);
                    (
                        "201 Created",
                        json!({ "upload_id": uid, "chunk_size": 1024 }).to_string(),
                    )
                }
                (ServerMode::OversizeReceived, "PUT") if path.contains("/uploads/") => (
                    "200 OK",
                    json!({ "received": 9_999_999u64, "attachment": Value::Null }).to_string(),
                ),
                (_, "PUT") if path.contains("/uploads/") => {
                    let uid = path.rsplit('/').next().unwrap_or("").to_owned();
                    let name = file_names
                        .get(&uid)
                        .cloned()
                        .unwrap_or_else(|| "file.txt".to_owned());
                    let line = format!(
                        "/data/attachments/{SID_A}/aaaaaaaa-bbbb-cccc-dddd-111111111111-{name}"
                    );
                    (
                        "200 OK",
                        json!({
                            "received": 1,
                            "attachment": {
                                "name": name,
                                "path": line,
                                "mime_type": "text/plain",
                                "size": 1,
                                "lines": [line]
                            }
                        })
                        .to_string(),
                    )
                }
                (_, "DELETE") if path.contains("/uploads/") => ("204 No Content", String::new()),
                _ => ("404 Not Found", String::new()),
            };

            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    FakeServer {
        base,
        log,
        stop,
        handle,
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("composer_attachments_fixes")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open_state(
    name: &str,
    base_url: &str,
    alpha_status: &str,
) -> (State, mpsc::Receiver<Command>, PathBuf) {
    let dir = temp_dir(name);
    let bots = json!([
        {"id": "b1", "session_id": SID_A, "name": "Alpha", "description": "First bot", "icon": "avatar:201", "status": alpha_status},
        {"id": "b2", "session_id": SID_B, "name": "Beta", "description": "Second bot", "icon": "avatar:202", "status": "idle"}
    ]);
    let source = Source::Daemon(Client::new(base_url));
    let (tx, _requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.online = true;
    let (cmd_tx, cmd_rx) = mpsc::channel();
    state.link = Some(Box::new(move |cmd| {
        let _ = cmd_tx.send(cmd);
    }));
    state.bots = serde_json::from_value(bots).unwrap();
    state.bots_loaded = true;
    state.select("b1");
    if let Some(c) = state.chats.get_mut(SID_A) {
        c.loaded = true;
    }
    while cmd_rx.try_recv().is_ok() {}
    (state, cmd_rx, dir)
}

#[test]
fn type_and_attach_during_upload_open_and_background_chat() {
    let srv = spawn_fake_server(ServerMode::Ok);
    let (mut state, cmd_rx, dir) = open_state("type_attach_during", &srv.base, "idle");
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    // 1. Open chat: type new text and attach another file during upload.
    let f1 = dir.join("first.txt");
    let f2 = dir.join("second.txt");
    std::fs::write(&f1, b"one").unwrap();
    std::fs::write(&f2, b"two").unwrap();
    state.attach_paths(&[f1]);
    state.draft = rune::TextEdit::new("initial text");
    state.send();

    // User types more text and attaches a second file before upload finishes.
    state.draft = rune::TextEdit::new("initial text + typed more");
    state.attach_paths(&[f2]);
    assert_eq!(state.attachments_of(SID_A).len(), 2);

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }

    assert_eq!(
        cmd_rx
            .try_iter()
            .filter(|c| matches!(c, Command::SendMessage { .. }))
            .count(),
        1
    );
    assert_eq!(
        state.draft.text, "initial text + typed more",
        "typed text during upload must be kept"
    );
    assert_eq!(
        state.attachments_of(SID_A).len(),
        1,
        "file attached during upload must be kept"
    );
    assert_eq!(state.attachments_of(SID_A)[0].name, "second.txt");

    // 2. Background chat: start upload in Alpha, type & attach in Alpha, switch to Beta, finish Alpha.
    let f3 = dir.join("third.txt");
    std::fs::write(&f3, b"three").unwrap();
    state.draft = rune::TextEdit::new("bg initial");
    state.send();
    state.draft = rune::TextEdit::new("bg initial + extra");
    state.attach_paths(&[f3]);
    state.select("b2"); // Now Alpha is a background chat!

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }

    assert_eq!(
        state.drafts.get(SID_A).map(|d| d.as_str()),
        Some("bg initial + extra"),
        "background chat draft modified during upload must be kept"
    );
    assert_eq!(state.attachments_of(SID_A).len(), 1);
    assert_eq!(state.attachments_of(SID_A)[0].name, "third.txt");

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn picture_over_2048px_and_over_10mb_are_scaled_and_compressed() {
    let dir = temp_dir("scale_pics");

    // 1. Picture > 2048 px (2400x1200) -> downscaled to 2048x1024.
    let big_dim = dir.join("wide.png");
    let rgba_wide = vec![120u8; 2400 * 1200 * 4];
    let png_wide = encode_png_rgba8(2400, 1200, &rgba_wide).unwrap();
    std::fs::write(&big_dim, &png_wide).unwrap();
    let res1 = add_paths(&[], &[big_dim]);
    assert!(res1.errors.is_empty(), "errors: {:?}", res1.errors);
    let AttachmentKind::Picture { dims, bytes, .. } = &res1.attachments[0].kind else {
        panic!("expected Picture");
    };
    assert!(
        dims[0].max(dims[1]) <= MAX_DIMENSION,
        "dims {dims:?} > {MAX_DIMENSION}"
    );
    assert_eq!(*dims, [2048, 1024]);
    assert!(bytes.len() <= MAX_UPLOAD_BYTES);

    // 2. Picture > 10 MB (noisy 2048x2048 RGBA PNG, incompressible by deflate) -> compressed <= MAX_UPLOAD_BYTES.
    let mut noisy = vec![0u8; 2048 * 2048 * 4];
    let mut seed: u32 = 0x1234_5678;
    for chunk in noisy.as_chunks_mut::<4>().0 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        chunk[0] = (seed >> 24) as u8;
        chunk[1] = (seed >> 16) as u8;
        chunk[2] = (seed >> 8) as u8;
        chunk[3] = 255;
    }
    let big_bytes_png = encode_png_rgba8(2048, 2048, &noisy).unwrap();
    assert!(
        big_bytes_png.len() > 10 * 1024 * 1024,
        "expected >10MB PNG, got {}",
        big_bytes_png.len()
    );
    let big_file = dir.join("heavy.png");
    std::fs::write(&big_file, &big_bytes_png).unwrap();
    let res2 = add_paths(&[], &[big_file]);
    assert!(res2.errors.is_empty(), "errors: {:?}", res2.errors);
    let AttachmentKind::Picture { bytes, mime, .. } = &res2.attachments[0].kind else {
        panic!("expected Picture");
    };
    assert!(
        bytes.len() <= MAX_UPLOAD_BYTES,
        "compressed size {} > {MAX_UPLOAD_BYTES}",
        bytes.len()
    );
    assert_eq!(mime, "image/jpeg");

    // 3. Pasted image > 2048 px takes the same scaling path.
    let res3 = add_pasted_image(&[], png_wide, [2400, 1200]);
    assert!(res3.errors.is_empty());
    let AttachmentKind::Picture { dims, .. } = &res3.attachments[0].kind else {
        panic!("expected Picture");
    };
    assert!(
        dims[0].max(dims[1]) <= MAX_DIMENSION,
        "pasted dims {dims:?} > {MAX_DIMENSION}"
    );
}

#[test]
fn second_of_three_files_fails_and_third_does_not_upload_on_its_own() {
    let srv = spawn_fake_server(ServerMode::FailSecondFile);
    let (mut state, cmd_rx, dir) = open_state("seq_fail", &srv.base, "idle");
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let p1 = dir.join("a.txt");
    let p2 = dir.join("b.txt");
    let p3 = dir.join("c.txt");
    std::fs::write(&p1, b"aaa").unwrap();
    std::fs::write(&p2, b"bbb").unwrap();
    std::fs::write(&p3, b"ccc").unwrap();
    state.attach_paths(&[p1, p2, p3]);
    state.send();

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }
    // Give worker a brief moment to make sure no 3rd upload was started.
    thread::sleep(std::time::Duration::from_millis(50));
    while let Ok(ev) = ev_rx.try_recv() {
        state.apply_upload(ev);
    }

    assert!(cmd_rx.try_iter().next().is_none(), "message must not send");
    let atts = state.attachments_of(SID_A);
    assert_eq!(atts.len(), 3);
    assert_eq!(atts[0].phase, UploadPhase::Done);
    assert!(matches!(atts[1].phase, UploadPhase::Failed(_)));
    assert_eq!(
        atts[2].phase,
        UploadPhase::Ready,
        "third file must stay Ready and not upload"
    );

    let posts: Vec<_> = srv
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.method == "POST" && r.path.ends_with("/uploads"))
        .map(|r| r.body.clone())
        .collect();
    assert_eq!(
        posts.len(),
        2,
        "only 1st and 2nd files should start upload: {posts:?}"
    );

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn bot_finishing_during_upload_decides_steer_at_send_time() {
    let srv = spawn_fake_server(ServerMode::Ok);
    let (mut state, cmd_rx, dir) = open_state("steer_at_send", &srv.base, "running");
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let f = dir.join("note.txt");
    std::fs::write(&f, b"hi").unwrap();
    state.attach_paths(&[f]);
    state.draft = rune::TextEdit::new("hello");
    state.send();

    // Bot finishes while upload is in flight.
    state.bots[0].status = "idle".to_owned();

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }

    let sent: Vec<_> = cmd_rx.try_iter().collect();
    assert_eq!(sent.len(), 1);
    assert!(
        matches!(sent[0], Command::SendMessage { .. }),
        "expected SendMessage (not Steer) when bot finished during upload, got {:?}",
        sent[0]
    );

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn received_above_file_size_errors_and_retry_without_tx_fails() {
    let srv = spawn_fake_server(ServerMode::OversizeReceived);
    let (mut state, _cmd_rx, dir) = open_state("oversize_rx", &srv.base, "idle");
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let f = dir.join("small.txt");
    std::fs::write(&f, b"abc").unwrap();
    state.attach_paths(&[f]);
    state.send();

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }
    assert!(matches!(
        state.attachments_of(SID_A)[0].phase,
        UploadPhase::Failed(_)
    ));

    // Retry without upload_tx must fail immediately, not stay Uploading.
    state.stop_uploads();
    let _ = worker.join();
    let id = state.attachments_of(SID_A)[0].id.clone();
    state.retry_attachment(&id);
    assert!(matches!(
        state.attachments_of(SID_A)[0].phase,
        UploadPhase::Failed(_)
    ));

    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn preparing_tile_holds_send_and_runs_off_ui_thread() {
    use mahcode_app::model::composer_prepare;
    let srv = spawn_fake_server(ServerMode::Ok);
    let (mut state, _cmd_rx, dir) = open_state("prepare_worker", &srv.base, "idle");
    let (prep_tx, prep_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_prepare(prep_tx);
    let worker = thread::spawn(move || {
        composer_prepare::run(prep_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let pic = dir.join("pic.png");
    let png = encode_png_rgba8(16, 16, &vec![90u8; 16 * 16 * 4]).unwrap();
    std::fs::write(&pic, png).unwrap();

    state.attach_paths(&[pic]);
    assert!(state.has_preparing_attachments(SID_A));
    assert_eq!(state.attachments_of(SID_A)[0].phase, UploadPhase::Preparing);

    // Send must be held while preparing.
    state.send();
    assert!(!state.has_pending_send(SID_A));

    let ev = ev_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    state.apply_prepare(ev);
    assert!(!state.has_preparing_attachments(SID_A));
    assert_eq!(state.attachments_of(SID_A)[0].phase, UploadPhase::Ready);

    state.stop_prepare();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}
