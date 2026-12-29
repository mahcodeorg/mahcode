//! Tests saving, conflict replay, rollback and live sync of `bot_order` against a fake HTTP
//! daemon implementing `/api/ui-state` with real revision checks.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::sidebar::order::{DropPlace, OrderMove};
use mahcode_app::model::sidebar::types::UiState;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{Reply, Request, State};
use serde_json::{Value, json};

#[derive(Default)]
struct FakeUiState {
    doc: Value,
    fail_status: Option<(u16, String)>,
    seen_patches: Vec<Value>,
}

fn spawn_fake_server(initial: Value) -> (String, Arc<Mutex<FakeUiState>>) {
    let shared = Arc::new(Mutex::new(FakeUiState {
        doc: initial,
        fail_status: None,
        seen_patches: Vec::new(),
    }));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::clone(&shared);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let header_end = loop {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break None;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(pos + 4);
                }
            };
            let Some(header_end) = header_end else {
                continue;
            };
            let header = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let first = header.lines().next().unwrap_or("");
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("");
            let content_len: usize = header
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while buf.len() < header_end + content_len {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[header_end..header_end + content_len]);

            let (status, reason, resp) = {
                let mut st = state.lock().unwrap();
                if method == "GET" {
                    (200, "OK", st.doc.to_string())
                } else if method == "PUT" {
                    if let Some((code, msg)) = &st.fail_status {
                        (
                            *code,
                            "Error",
                            json!({ "error": "server_error", "message": msg }).to_string(),
                        )
                    } else {
                        let req: Value = serde_json::from_str(&body).unwrap();
                        let base_rev = req["base_revision"].as_u64().unwrap_or(0);
                        let cur_rev = st.doc["revision"].as_u64().unwrap_or(0);
                        let patch = req["patch"].clone();
                        st.seen_patches.push(patch.clone());
                        if base_rev != cur_rev {
                            let cur = st.doc.clone();
                            (
                                409,
                                "Conflict",
                                json!({ "error": "revision_conflict", "current": cur }).to_string(),
                            )
                        } else {
                            st.doc["revision"] = json!(cur_rev + 1);
                            if let Some(order) = patch.get("bot_order") {
                                st.doc["bot_order"] = order.clone();
                            }
                            (200, "OK", st.doc.to_string())
                        }
                    }
                } else {
                    (404, "Not Found", "{}".to_owned())
                }
            };
            let reply = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                resp.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}"), shared)
}

fn bot(id: &str, created_at: i64) -> Bot {
    Bot {
        id: id.to_owned(),
        session_id: format!("s-{id}"),
        name: id.to_owned(),
        created_at,
        ..Bot::default()
    }
}

fn mv(id: &str, target_id: &str, place: DropPlace) -> OrderMove {
    OrderMove {
        id: id.to_owned(),
        target_id: target_id.to_owned(),
        place,
    }
}

fn ids(state: &State) -> Vec<String> {
    state.bots.iter().map(|b| b.id.clone()).collect()
}

fn make_state(url: &str) -> (State, mpsc::Receiver<Request>, Source) {
    let (tx, rx) = mpsc::channel();
    let source = Source::Daemon(Client::new(url));
    let mut state = State::new(url.to_owned(), tx);
    state.apply(Reply::Bots(Ok(vec![bot("a", 1), bot("b", 2), bot("c", 3)])));
    (state, rx, source)
}

#[test]
fn saves_move_with_only_bot_order_patch_and_preserves_other_keys() {
    let initial = json!({
        "revision": 1,
        "prefs": { "sidebar": { "show_models": false } },
        "active_workspace_id": "ws-1",
        "bot_order": ["a", "b", "c"],
    });
    let (url, server) = spawn_fake_server(initial);
    let (mut state, rx, source) = make_state(&url);
    state.apply(Reply::BotOrder(source.ui_state()));

    state.move_bot(
        mv("c", "a", DropPlace::Before),
        vec!["a".into(), "b".into(), "c".into()],
    );
    assert_eq!(ids(&state), vec!["c", "a", "b"]);

    loader::serve_pending(&mut state, &rx, &source);
    assert_eq!(state.ui_state_revision, 2);
    assert_eq!(state.bot_order, vec!["c", "a", "b"]);
    assert!(state.pending_moves.is_empty());
    assert_eq!(state.order_error, None);

    let st = server.lock().unwrap();
    assert_eq!(st.seen_patches.len(), 1);
    let patch_obj = st.seen_patches[0].as_object().unwrap();
    assert_eq!(patch_obj.keys().collect::<Vec<_>>(), vec!["bot_order"]);
    assert_eq!(st.doc["active_workspace_id"], json!("ws-1"));
    assert_eq!(st.doc["prefs"]["sidebar"]["show_models"], json!(false));
}

#[test]
fn replays_move_after_revision_conflict_and_succeeds() {
    let initial = json!({
        "revision": 1,
        "bot_order": ["a", "b", "c"],
    });
    let (url, server) = spawn_fake_server(initial);
    let (mut state, rx, source) = make_state(&url);
    state.apply(Reply::BotOrder(source.ui_state()));

    // Another client reorders first, bumping the daemon to revision 2.
    {
        let mut st = server.lock().unwrap();
        st.doc["revision"] = json!(2);
        st.doc["bot_order"] = json!(["b", "a", "c"]);
    }

    state.move_bot(
        mv("c", "b", DropPlace::Before),
        vec!["a".into(), "b".into(), "c".into()],
    );
    loader::serve_pending(&mut state, &rx, &source);

    assert_eq!(state.order_error, None);
    assert_eq!(state.bot_order, vec!["c", "b", "a"]);
    assert_eq!(ids(&state), vec!["c", "b", "a"]);
    assert_eq!(state.ui_state_revision, 3);
    assert_eq!(
        server.lock().unwrap().doc["bot_order"],
        json!(["c", "b", "a"])
    );
}

#[test]
fn quick_successive_moves_are_saved_in_turn_without_losing_moves() {
    let initial = json!({ "revision": 1, "bot_order": [] });
    let (url, server) = spawn_fake_server(initial);
    let (mut state, rx, source) = make_state(&url);
    state.apply(Reply::BotOrder(source.ui_state()));

    let known = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
    state.move_bot(mv("c", "a", DropPlace::Before), known.clone());
    // First batch is now in flight; make a second move before it completes.
    let first_req = rx.try_recv().unwrap();
    state.move_bot(mv("b", "c", DropPlace::Before), known);
    assert_eq!(ids(&state), vec!["b", "c", "a"]);
    // No second request yet: one batch at a time.
    assert!(rx.try_recv().is_err());

    // Complete first batch; second batch should be sent immediately afterwards.
    let first_reply = loader::fetch(&source, first_req).unwrap();
    state.apply(first_reply);
    assert_eq!(state.pending_moves.len(), 1);
    assert_eq!(ids(&state), vec!["b", "c", "a"]);
    loader::serve_pending(&mut state, &rx, &source);

    assert!(state.pending_moves.is_empty());
    assert_eq!(state.bot_order, vec!["b", "c", "a"]);
    assert_eq!(
        server.lock().unwrap().doc["bot_order"],
        json!(["b", "c", "a"])
    );
}

#[test]
fn failed_save_rolls_back_and_sets_web_error_message() {
    let initial = json!({ "revision": 1, "bot_order": ["a", "b", "c"] });
    let (url, server) = spawn_fake_server(initial);
    let (mut state, rx, source) = make_state(&url);
    state.apply(Reply::BotOrder(source.ui_state()));
    server.lock().unwrap().fail_status = Some((500, "disk full".to_owned()));

    state.move_bot(
        mv("c", "a", DropPlace::Before),
        vec!["a".into(), "b".into(), "c".into()],
    );
    assert_eq!(ids(&state), vec!["c", "a", "b"]);

    loader::serve_pending(&mut state, &rx, &source);
    assert_eq!(ids(&state), vec!["a", "b", "c"]);
    assert!(state.pending_moves.is_empty());
    assert_eq!(
        state.order_error.as_deref(),
        Some("Could not save the bot order: disk full")
    );
}

#[test]
fn ui_state_changed_updates_live_and_ignores_echo_or_older_revision() {
    let (url, _) = spawn_fake_server(json!({ "revision": 2, "bot_order": ["a", "b", "c"] }));
    let (mut state, rx, source) = make_state(&url);
    state.apply(Reply::BotOrder(source.ui_state()));
    assert_eq!(state.ui_state_revision, 2);

    // Same revision (own echo) or older revision: ignored, no refetch.
    for rev in [1, 2] {
        state.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::UiStateChanged {
                revision: Some(rev),
                state: Some(UiState {
                    revision: rev,
                    bot_order: vec!["c".into(), "b".into(), "a".into()],
                    ..UiState::default()
                }),
            },
        )]));
    }
    assert_eq!(ids(&state), vec!["a", "b", "c"]);
    assert!(rx.try_recv().is_err());

    // Newer revision with inline state: updates immediately without refetching.
    state.live(Incoming::Messages(vec![ServerMessage::Event(
        Event::UiStateChanged {
            revision: Some(3),
            state: Some(UiState {
                revision: 3,
                bot_order: vec!["c".into(), "a".into(), "b".into()],
                ..UiState::default()
            }),
        },
    )]));
    assert_eq!(state.ui_state_revision, 3);
    assert_eq!(ids(&state), vec!["c", "a", "b"]);
    assert!(rx.try_recv().is_err());
}
