//! Failing-first tests for attaching files and pictures to a message in `rune-app`:
//! - validation & limits (20 files, 30 MB, empty files, folders)
//! - chunked upload worker against a local fake HTTP server (never 127.0.0.1:4040)
//! - send waits for uploads, keeps text & files on failure, retries, cancels on remove
//! - per-chat ownership (switching bots keeps attachments per chat)
//! - headless UI: drop on chat + drag overlay, `+` file dialog, clipboard paste,
//!   strip thumbnails/chips/remove/retry, and no layers or frames at rest

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::composer_attachments::{
    MAX_ATTACHMENTS, MAX_FILE_BYTES, UploadPhase, add_paths, build_message_content, folder_reason,
    format_size, reject_reason,
};
use mahcode_app::model::source::Source;
use mahcode_app::model::uploads;
use mahcode_app::model::wire::Command;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, ClipboardContent, ClipboardImage, Env, encode_png_rgba8};
use serde_json::{Value, json};

const SID_A: &str = "11111111-2222-3333-4444-555555555555";
const SID_B: &str = "22222222-3333-4444-5555-666666666666";

fn sample_png(w: u32, h: u32) -> Vec<u8> {
    let rgba = vec![80u8; (w * h * 4) as usize];
    encode_png_rgba8(w, h, &rgba).expect("encode png")
}

#[derive(Clone, Debug)]
struct RecordedReq {
    method: String,
    path: String,
    _body: String,
}

#[derive(Clone)]
enum FakeMode {
    Transient502Once { chunk_size: usize },
    AlwaysFail500,
    Legacy404,
}

struct FakeServer {
    base: String,
    log: Arc<Mutex<Vec<RecordedReq>>>,
    stop: Arc<Mutex<bool>>,
    handle: thread::JoinHandle<()>,
}

fn spawn_fake_server(mode: FakeMode) -> FakeServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let log = Arc::new(Mutex::new(Vec::<RecordedReq>::new()));
    let stop = Arc::new(Mutex::new(false));
    let log_c = Arc::clone(&log);
    let stop_c = Arc::clone(&stop);

    listener.set_nonblocking(true).ok();
    let handle = thread::spawn(move || {
        let mut failed_once = false;
        let mut upload_seq = 0usize;
        let mut received_map = std::collections::HashMap::<String, Vec<u8>>::new();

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
                _body: body.clone(),
            });

            let (status, resp_body) = match (&mode, method.as_str()) {
                (FakeMode::AlwaysFail500, "POST") if path.ends_with("/uploads") => (
                    "500 Internal Server Error",
                    json!({ "error": "disk full" }).to_string(),
                ),
                (FakeMode::Legacy404, "POST") if path.ends_with("/uploads") => (
                    "404 Not Found",
                    json!({ "error": "not found" }).to_string(),
                ),
                (FakeMode::Legacy404, "POST") if path.ends_with("/attachments") => (
                    "201 Created",
                    json!({
                        "name": "aaaaaaaa-bbbb-cccc-dddd-111111111111.png",
                        "path": format!("/data/attachments/{SID_A}/aaaaaaaa-bbbb-cccc-dddd-111111111111.png"),
                        "mime_type": "image/png",
                        "size": 120,
                        "lines": []
                    })
                    .to_string(),
                ),
                (_, "POST") if path.ends_with("/uploads") => {
                    upload_seq += 1;
                    let uid = format!("00000000-0000-0000-0000-{upload_seq:012}");
                    received_map.insert(uid.clone(), Vec::new());
                    let chunk_size = match mode {
                        FakeMode::Transient502Once { chunk_size } => chunk_size,
                        _ => 1024,
                    };
                    (
                        "201 Created",
                        json!({ "upload_id": uid, "chunk_size": chunk_size }).to_string(),
                    )
                }
                (_, "PUT") if path.contains("/uploads/") => {
                    let uid = path.rsplit('/').next().unwrap_or("").to_owned();
                    if matches!(mode, FakeMode::Transient502Once { .. }) && !failed_once {
                        failed_once = true;
                        (
                            "502 Bad Gateway",
                            json!({ "error": "temporary hiccup" }).to_string(),
                        )
                    } else {
                        let v: Value = serde_json::from_str(&body).unwrap_or_default();
                        let b64 = v["data"].as_str().unwrap_or("");
                        use base64::Engine;
                        let decoded = base64::engine::general_purpose::STANDARD
                            .decode(b64)
                            .unwrap_or_default();
                        let entry = received_map.entry(uid).or_default();
                        entry.extend_from_slice(&decoded);
                        let received = entry.len() as u64;
                        let is_png = entry.starts_with(b"\x89PNG");
                        // Finish on second chunk or small single chunk
                        let attachment = if received >= 1 {
                            let stored_name = if is_png {
                                "aaaaaaaa-bbbb-cccc-dddd-111111111111.png"
                            } else {
                                "aaaaaaaa-bbbb-cccc-dddd-222222222222-notes.txt"
                            };
                            let line = format!("/data/attachments/{SID_A}/{stored_name}");
                            Some(json!({
                                "name": stored_name,
                                "path": line,
                                "mime_type": if is_png { "image/png" } else { "text/plain" },
                                "size": received,
                                "lines": [line]
                            }))
                        } else {
                            None
                        };
                        (
                            "200 OK",
                            json!({ "received": received, "attachment": attachment }).to_string(),
                        )
                    }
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
        .join("composer_attachments_tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open_state_with_bots(
    name: &str,
    base_url: Option<&str>,
) -> (State, mpsc::Receiver<Command>, PathBuf) {
    let dir = temp_dir(name);
    let bots = json!([
        {"id": "b1", "session_id": SID_A, "name": "Alpha", "description": "First bot", "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": SID_B, "name": "Beta", "description": "Second bot", "icon": "avatar:202", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join(format!("m_{SID_A}.json")), "[]").unwrap();
    std::fs::write(dir.join(format!("m_{SID_B}.json")), "[]").unwrap();

    let source = match base_url {
        Some(url) => Source::Daemon(Client::new(url)),
        None => Source::Fixtures(dir.clone()),
    };
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.online = true;
    let (cmd_tx, cmd_rx) = mpsc::channel();
    state.link = Some(Box::new(move |cmd| {
        let _ = cmd_tx.send(cmd);
    }));
    if base_url.is_none() {
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
    } else {
        state.bots = serde_json::from_value(bots).unwrap();
        state.bots_loaded = true;
    }
    state.select("b1");
    if base_url.is_none() {
        loader::serve_pending(&mut state, &requests, &source);
    } else if let Some(c) = state.chats.get_mut(SID_A) {
        c.loaded = true;
    }
    while cmd_rx.try_recv().is_ok() {}
    (state, cmd_rx, dir)
}

fn take_sent(cmd_rx: &mpsc::Receiver<Command>) -> Vec<Command> {
    cmd_rx
        .try_iter()
        .filter(|c| matches!(c, Command::SendMessage { .. } | Command::Steer { .. }))
        .collect()
}

#[test]
fn validation_matches_web_messages_and_limits() {
    assert_eq!(
        reject_reason("empty.txt", 0).as_deref(),
        Some("empty.txt is empty.")
    );
    assert_eq!(reject_reason("", 0).as_deref(), Some("File is empty."));
    assert_eq!(
        reject_reason("big.bin", MAX_FILE_BYTES + 1).as_deref(),
        Some("big.bin is 31 MB. Files can be up to 30 MB.")
    );
    assert_eq!(
        folder_reason("docs"),
        "docs is a folder. Attach the files inside it instead."
    );
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(1500), "2 KB");
    assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
    assert_eq!(
        build_message_content("hello ", &["/a/b.png".into()]),
        "hello\n\n/a/b.png"
    );
    assert_eq!(
        build_message_content("   ", &["/a/b.png".into(), "/a/c.txt".into()]),
        "/a/b.png\n/a/c.txt"
    );

    let dir = temp_dir("limits");
    let sub = dir.join("subdir");
    std::fs::create_dir_all(&sub).unwrap();
    let empty = dir.join("zero.txt");
    std::fs::write(&empty, b"").unwrap();
    let mut paths = vec![sub, empty];
    for i in 0..22 {
        let p = dir.join(format!("f{i}.txt"));
        std::fs::write(&p, b"ok").unwrap();
        paths.push(p);
    }
    let res = add_paths(&[], &paths);
    assert_eq!(res.attachments.len(), MAX_ATTACHMENTS);
    assert_eq!(
        res.errors,
        vec![
            "subdir is a folder. Attach the files inside it instead.",
            "zero.txt is empty.",
            "Up to 20 files per message (2 not added).",
        ]
    );
}

#[test]
fn chunked_upload_sends_after_completion_and_retries_502() {
    let srv = spawn_fake_server(FakeMode::Transient502Once { chunk_size: 4096 });
    let (mut state, cmd_rx, dir) = open_state_with_bots("upload_ok", Some(&srv.base));
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let pic = dir.join("pic.png");
    std::fs::write(&pic, sample_png(16, 16)).unwrap();
    state.attach_paths(&[pic]);
    state.draft = rune::TextEdit::new("Look at this");
    state.send();

    // Wait for upload events and apply them on state.
    while state.has_pending_send(SID_A) {
        if let Ok(ev) = ev_rx.recv_timeout(std::time::Duration::from_secs(5)) {
            state.apply_upload(ev);
        } else {
            panic!("timed out waiting for upload completion");
        }
    }

    let sent = take_sent(&cmd_rx);
    assert_eq!(sent.len(), 1, "expected one SendMessage command");
    match &sent[0] {
        Command::SendMessage {
            session_id,
            content,
            ..
        } => {
            assert_eq!(session_id, SID_A);
            assert!(content.starts_with("Look at this\n\n/data/attachments/"));
        }
        other => panic!("unexpected command: {other:?}"),
    }
    assert!(state.draft.text.is_empty());
    assert!(state.attachments_of(SID_A).is_empty());

    let reqs = srv.log.lock().unwrap();
    assert!(
        reqs.iter()
            .any(|r| r.method == "POST" && r.path.ends_with("/uploads"))
    );
    assert!(
        reqs.iter().filter(|r| r.method == "PUT").count() >= 2,
        "expected 502 retry"
    );

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn failed_upload_keeps_text_and_files_and_per_chat_ownership_holds() {
    let srv = spawn_fake_server(FakeMode::AlwaysFail500);
    let (mut state, cmd_rx, dir) = open_state_with_bots("upload_fail", Some(&srv.base));
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let txt = dir.join("notes.txt");
    std::fs::write(&txt, b"hello").unwrap();
    state.attach_paths(&[txt]);
    state.draft = rune::TextEdit::new("Keep me");
    state.send();

    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("upload fail event");
        state.apply_upload(ev);
    }

    assert!(
        take_sent(&cmd_rx).is_empty(),
        "must not send when upload fails"
    );
    assert_eq!(state.draft.text, "Keep me");
    assert_eq!(state.attachments_of(SID_A).len(), 1);
    assert!(matches!(
        state.attachments_of(SID_A)[0].phase,
        UploadPhase::Failed(_)
    ));

    // Switch to Beta: Alpha's attachments must stay with Alpha and never send to Beta.
    state.select("b2");
    assert!(state.attachments_of(SID_B).is_empty());
    state.draft = rune::TextEdit::new("Only Beta text");
    state.send();
    let sent = take_sent(&cmd_rx);
    assert_eq!(sent.len(), 1);
    match &sent[0] {
        Command::SendMessage {
            session_id,
            content,
            ..
        } => {
            assert_eq!(session_id, SID_B);
            assert_eq!(content, "Only Beta text");
        }
        other => panic!("unexpected command: {other:?}"),
    }
    // Switching back to Alpha still has Alpha's failed attachment and draft.
    state.select("b1");
    assert_eq!(state.draft.text, "Keep me");
    assert_eq!(state.attachments_of(SID_A).len(), 1);

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

#[test]
fn legacy_404_falls_back_for_pictures_and_refuses_files() {
    let srv = spawn_fake_server(FakeMode::Legacy404);
    let (mut state, cmd_rx, dir) = open_state_with_bots("legacy", Some(&srv.base));
    let (up_tx, up_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    state.connect_uploads(up_tx);
    let client = Client::new(&srv.base);
    let worker = thread::spawn(move || {
        uploads::run(client, up_rx, move |ev| {
            let _ = ev_tx.send(ev);
        })
    });

    let pic = dir.join("p.png");
    std::fs::write(&pic, sample_png(8, 8)).unwrap();
    state.attach_paths(&[pic]);
    state.send();
    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }
    assert_eq!(take_sent(&cmd_rx).len(), 1);
    assert!(
        srv.log
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.method == "POST" && r.path.ends_with("/attachments"))
    );

    let txt = dir.join("doc.txt");
    std::fs::write(&txt, b"abc").unwrap();
    state.attach_paths(&[txt]);
    state.send();
    while state.has_pending_send(SID_A) {
        let ev = ev_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        state.apply_upload(ev);
    }
    assert!(take_sent(&cmd_rx).is_empty());
    assert!(matches!(
        &state.attachments_of(SID_A)[0].phase,
        UploadPhase::Failed(msg) if msg.contains("Update mahcode on your computer to attach files.")
    ));

    state.stop_uploads();
    let _ = worker.join();
    *srv.stop.lock().unwrap() = true;
    let _ = srv.handle.join();
}

fn click_key(rt: &mut rune::Runtime<State>, key: &str) {
    let r = rt.presented(key).expect(key).0;
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn headless_drop_plus_button_paste_and_no_layers_or_frames_at_rest() {
    let (state, _cmd_rx, dir) = open_state_with_bots("headless_ui", None);
    let mut spec = AppSpec::without_init("test", (1500.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1500.0, 900.0), Env::new(true, 1.0));
    rt.set_paint_keep_copies(true);
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "baseline before attachments must not draw layers"
    );

    let pic = dir.join("snap.png");
    let doc = dir.join("readme.txt");
    std::fs::write(&pic, sample_png(24, 24)).unwrap();
    std::fs::write(&doc, b"hello world").unwrap();

    // 1. Drag over chat shows drop overlay, then drop adds files.
    let drop_at = Some((500.0, 400.0));
    rt.drag_files(vec![pic.clone(), doc.clone()], drop_at);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.composer_dragging,
        "dragging over chat sets composer_dragging (has_drop_targets={}, drop_hovered={:?}, bot_chat={:?}, drop_at={drop_at:?})",
        rt.has_drop_targets(),
        rt.drop_hovered(),
        rt.presented("bot-chat").map(|x| x.0),
    );
    assert!(
        rt.presented("drop-files-overlay").is_some(),
        "drop overlay shown while dragging"
    );
    rt.drop_files(vec![pic.clone(), doc.clone()], drop_at);
    rt.frame(1.0 / 60.0);
    rt.state.composer_thumbs.wait_all();
    rt.frame(1.0);
    rt.frame(1.0);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.composer_dragging, "drop clears composer_dragging");
    assert_eq!(rt.state.attachments_of(SID_A).len(), 2);
    let layer_info: Vec<String> = rt
        .instances()
        .iter()
        .filter(|i| matches!(i.kind(), Some(k) if format!("{k:?}").contains("Layer")))
        .map(|i| format!("{:?}@{:?}", i.kind(), i.rect))
        .collect();
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "attachments at rest after drop must not draw layers (layers={layer_info:?})"
    );

    // 2. + button opens multi-file dialog.
    let pic2 = dir.join("snap2.png");
    std::fs::write(&pic2, sample_png(24, 24)).unwrap();
    click_key(&mut rt, "attach");
    let (dialog_id, _kind, multiple, _opts) = rt.take_file_dialog().expect("file dialog");
    assert!(multiple);
    rt.answer_file_dialog(
        dialog_id,
        Ok(rune::file_dialog::DialogAnswer::Many(Some(vec![pic2]))),
    );
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.attachments_of(SID_A).len(), 3);

    // 3. Paste image attaches it; paste text+image pastes text only.
    let clip_img = ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap();
    click_key(&mut rt, "draft");
    rt.paste_content(ClipboardContent::default().with_image(clip_img));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.attachments_of(SID_A).len(), 4);

    // Paste text + image (Word/Excel case) -> pastes text only, does not add another attachment.
    let clip_img2 = ClipboardImage::from_rgba(2, 2, &[200; 16]).unwrap();
    rt.paste_content(ClipboardContent::new("hello").with_image(clip_img2));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.attachments_of(SID_A).len(), 4);
    assert_eq!(rt.state.draft.text, "hello");

    // 4. Remove button removes item.
    let first_id = rt.state.attachments_of(SID_A)[0].id.clone();
    click_key(&mut rt, &format!("remove-att-{first_id}"));
    assert_eq!(rt.state.attachments_of(SID_A).len(), 3);

    // 5. At rest: no layers, no whole-window damage, no animating, no wake deadline.
    click_key(&mut rt, "overview-collapse");
    click_key(&mut rt, "overview-toggle");
    rt.state.composer_thumbs.wait_all();
    rt.frame(1.0);
    rt.frame(1.0);
    rt.frame(1.0 / 60.0);
    let layer_info: Vec<String> = rt
        .instances()
        .iter()
        .filter(|i| matches!(i.kind(), Some(k) if format!("{k:?}").contains("Layer")))
        .map(|i| format!("{:?}@{:?}", i.kind(), i.rect))
        .collect();
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "must not draw layers at rest (layers={layer_info:?})"
    );
    if let Some(hints) = rt.damage_hints() {
        assert!(
            hints.full_reason.is_none() || hints.full_reason == Some("first spatial"),
            "no whole-window damage at rest: {:?}",
            hints.full_reason
        );
    }
    assert!(!rt.animating(), "must not animate at rest");
    assert!(
        rt.wake_deadline().is_none(),
        "must ask for no frames at rest"
    );
}

fn rect_eq(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 0.5)
}

#[test]
fn headless_progress_bar_inset_rounded_and_error_centered() {
    let (state, _cmd_rx, dir) = open_state_with_bots("headless_polish", None);
    let mut spec = AppSpec::without_init("test", (1500.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1500.0, 900.0), Env::new(true, 1.0));
    rt.set_paint_keep_copies(true);

    let pic = dir.join("snap.png");
    let doc = dir.join("notes.txt");
    std::fs::write(&pic, sample_png(24, 24)).unwrap();
    std::fs::write(&doc, b"hello world").unwrap();
    rt.state.attach_paths(&[pic, doc]);

    let thumb_id;
    let file_id;
    {
        let entry = rt.state.attachments.get_mut(SID_A).unwrap();
        assert_eq!(entry.items.len(), 2);
        entry.items[0].phase = UploadPhase::Uploading;
        entry.items[0].progress = 0.5;
        thumb_id = entry.items[0].id.clone();
        entry.items[1].phase = UploadPhase::Uploading;
        entry.items[1].progress = 0.5;
        file_id = entry.items[1].id.clone();
        entry.errors = vec!["File too large (max 30 MB).".to_owned()];
    }

    rt.frame(1.0 / 60.0);
    rt.state.composer_thumbs.wait_all();
    rt.frame(1.0 / 60.0);

    // 1. Thumbnail progress bar lies inside thumbnail rect inset by 8px corner radius.
    let thumb_rect = rt.presented(&format!("att-thumb-{thumb_id}")).unwrap().0;
    let thumb_bar = rt.presented(&format!("att-progress-{thumb_id}")).unwrap().0;
    assert!(
        thumb_bar[0] >= thumb_rect[0] + 8.0 - 0.5
            && thumb_bar[0] + thumb_bar[2] <= thumb_rect[0] + thumb_rect[2] - 8.0 + 0.5
            && thumb_bar[1] >= thumb_rect[1]
            && thumb_bar[1] + thumb_bar[3] <= thumb_rect[1] + thumb_rect[3],
        "thumbnail bar {thumb_bar:?} must lie inside thumb {thumb_rect:?} inset by 8px radius"
    );

    // 2. File chip progress bar lies inside chip rect inset by 9px corner radius (radius::M).
    let chip_rect = rt.presented(&format!("att-file-{file_id}")).unwrap().0;
    let chip_bar = rt.presented(&format!("att-progress-{file_id}")).unwrap().0;
    assert!(
        chip_bar[0] >= chip_rect[0] + 9.0 - 0.5
            && chip_bar[0] + chip_bar[2] <= chip_rect[0] + chip_rect[2] - 9.0 + 0.5
            && chip_bar[1] >= chip_rect[1]
            && chip_bar[1] + chip_bar[3] <= chip_rect[1] + chip_rect[3],
        "chip bar {chip_bar:?} must lie inside chip {chip_rect:?} inset by 9px radius"
    );

    // 3. Both track and fill bars have rounded ends (radius >= 1.5, no square ends).
    let instances = rt.instances();
    for (label, bar) in [("thumb", thumb_bar), ("chip", chip_bar)] {
        let track = instances
            .iter()
            .find(|i| rect_eq(i.rect, bar))
            .unwrap_or_else(|| panic!("{label} track instance missing for {bar:?}"));
        assert!(
            track.radii.iter().all(|&r| r >= 1.5),
            "{label} track must have rounded ends, got {:?}",
            track.radii
        );
        let fill_expected = [bar[0], bar[1], (bar[2] * 0.5).round(), bar[3]];
        let fill = instances
            .iter()
            .find(|i| rect_eq(i.rect, fill_expected))
            .unwrap_or_else(|| panic!("{label} fill instance missing for {fill_expected:?}"));
        assert!(
            fill.radii.iter().all(|&r| r >= 1.5),
            "{label} fill must have rounded ends, got {:?}",
            fill.radii
        );
    }

    // 4. Single-line error text centre y ≈ close button centre y.
    let err_rect = rt.presented("attachment-error-0").unwrap().0;
    let close_rect = rt.presented("dismiss-attachment-errors").unwrap().0;
    let err_cy = err_rect[1] + err_rect[3] * 0.5;
    let close_cy = close_rect[1] + close_rect[3] * 0.5;
    assert!(
        (err_cy - close_cy).abs() <= 1.5,
        "single-line error centre y ({err_cy}) must match close button centre y ({close_cy})"
    );

    // 5. Multi-line errors stay top-aligned with the close button at the top.
    {
        let entry = rt.state.attachments.get_mut(SID_A).unwrap();
        entry.errors = vec![
            "First error line.".to_owned(),
            "Second error line.".to_owned(),
        ];
    }
    click_key(&mut rt, "overview-collapse");
    click_key(&mut rt, "overview-toggle");
    let err0_rect = rt.presented("attachment-error-0").unwrap().0;
    let err1_rect = rt.presented("attachment-error-1").unwrap().0;
    let list_rect = rt.presented("attachment-error-list").unwrap().0;
    let close_rect_multi = rt.presented("dismiss-attachment-errors").unwrap().0;
    assert!(err1_rect[1] > err0_rect[1]);
    assert!(
        (list_rect[1] - close_rect_multi[1]).abs() <= 0.5,
        "multi-line error list top ({}) must stay aligned with close button top ({})",
        list_rect[1],
        close_rect_multi[1]
    );
}
