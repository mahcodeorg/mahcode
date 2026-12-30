//! Tests for workspace layout sync: GET/PUT, 409 rebase, late replies, anchoring, WS ignore.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use mahcode_app::model::layout::sync::{
    LayoutSync, LayoutSyncOp, PutOutcome, SYNC_DEBOUNCE_SECS, get_workspace_layout,
    put_workspace_layout, resolve_layout_workspace_id,
};
use mahcode_app::model::layout::{
    LayoutDocument, PutLayoutRequest, TabKind, create_default_session_layout, find_tab_by_ref,
};
use mahcode_app::model::wire;
use mahcode_app::ui::{Reply, Request, State, SwitchOutcome};

#[derive(Default)]
struct ServerState {
    requests: Vec<(String, String, String)>,
    next_put_conflict: Option<LayoutDocument>,
    doc: Option<LayoutDocument>,
}

fn start_fake_server(initial_doc: LayoutDocument) -> (String, Arc<Mutex<ServerState>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(false).unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(ServerState {
        doc: Some(initial_doc),
        ..Default::default()
    }));
    let shared = state.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut stream = stream;
            let mut buf = [0u8; 8192];
            let Ok(n) = stream.read(&mut buf) else {
                continue;
            };
            if n == 0 {
                continue;
            }
            let raw = String::from_utf8_lossy(&buf[..n]);
            let mut lines = raw.lines();
            let first = lines.next().unwrap_or("");
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("").to_owned();
            let path = parts.next().unwrap_or("").to_owned();
            let body = raw
                .split_once("\r\n\r\n")
                .map(|(_, b)| b.trim_end_matches('\0').to_owned())
                .unwrap_or_default();

            let mut guard = shared.lock().unwrap();
            guard
                .requests
                .push((method.clone(), path.clone(), body.clone()));

            let (status, resp_body) = if method == "GET" && path.ends_with("/layout") {
                let doc = guard.doc.clone().unwrap();
                (200, serde_json::to_string(&doc).unwrap())
            } else if method == "PUT" && path.ends_with("/layout") {
                if let Some(conflict_doc) = guard.next_put_conflict.take() {
                    let payload = serde_json::json!({
                        "error": "revision_conflict",
                        "current": conflict_doc,
                    });
                    (409, payload.to_string())
                } else {
                    let req: PutLayoutRequest = serde_json::from_str(&body).unwrap();
                    let next_doc = LayoutDocument {
                        workspace_id: guard.doc.as_ref().unwrap().workspace_id.clone(),
                        revision: req.base_revision + 1,
                        layout: Some(req.layout),
                    };
                    guard.doc = Some(next_doc.clone());
                    (200, serde_json::to_string(&next_doc).unwrap())
                }
            } else {
                (404, "{}".to_owned())
            };

            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}"), state)
}

#[test]
fn http_get_and_put_handle_200_and_409_conflict() {
    let initial = create_default_session_layout("s1", "t1", "g1", 1_000);
    let remote = create_default_session_layout("s-remote", "t-remote", "g1", 1_001);
    let (base, server) = start_fake_server(LayoutDocument {
        workspace_id: "ws-1".into(),
        revision: 1,
        layout: Some(initial.clone()),
    });
    let client = mahcode_app::model::api::Client::new(&base);
    let got = get_workspace_layout(&client, "ws-1").unwrap();
    assert_eq!(got.revision, 1);
    assert_eq!(got.layout, Some(initial.clone()));

    server.lock().unwrap().next_put_conflict = Some(LayoutDocument {
        workspace_id: "ws-1".into(),
        revision: 5,
        layout: Some(remote.clone()),
    });

    let res = put_workspace_layout(
        &client,
        "ws-1",
        &PutLayoutRequest {
            base_revision: 1,
            layout: initial.clone(),
        },
    )
    .unwrap();
    let conflict = res.unwrap_err();
    assert_eq!(conflict.revision, 5);
    assert_eq!(conflict.layout, Some(remote));

    let saved = put_workspace_layout(
        &client,
        "ws-1",
        &PutLayoutRequest {
            base_revision: 5,
            layout: initial,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(saved.revision, 6);
}

#[test]
fn layout_sync_rebases_on_409_and_ignores_late_replies() {
    let initial = create_default_session_layout("s1", "t1", "g1", 1_000);
    let mut sync = LayoutSync::default();
    let (ws, get_seq) = sync.ensure_workspace(Some("ws-1")).unwrap();
    assert_eq!(ws, "ws-1");

    // Late reply with wrong seq or wrong workspace is ignored.
    assert!(
        sync.apply_get_reply(
            "ws-1",
            get_seq + 99,
            Ok(LayoutDocument {
                workspace_id: "ws-1".into(),
                revision: 1,
                layout: Some(initial.clone()),
            }),
            None,
            1_000,
            1.0,
        )
        .is_none()
    );
    assert!(
        sync.apply_get_reply(
            "ws-other",
            get_seq,
            Ok(LayoutDocument {
                workspace_id: "ws-other".into(),
                revision: 1,
                layout: Some(initial.clone()),
            }),
            None,
            1_000,
            1.0,
        )
        .is_none()
    );

    let loaded = sync
        .apply_get_reply(
            "ws-1",
            get_seq,
            Ok(LayoutDocument {
                workspace_id: "ws-1".into(),
                revision: 1,
                layout: Some(initial.clone()),
            }),
            None,
            1_000,
            1.0,
        )
        .unwrap();
    assert!(sync.ready);

    // Record local op and flush after debounce.
    let op = LayoutSyncOp::OpenSession {
        session_id: "s-local".into(),
        tab_id: "t-local".into(),
        group_id: "g-local".into(),
        split: false,
        target_group_id: None,
        now_ms: 1_001,
    };
    let local_layout = op.apply(loaded);
    sync.record_op(op, 1.0);
    assert!(sync.poll_flush(1.1, Some(&local_layout)).is_none());
    let (put_ws, put_seq, req) = sync
        .poll_flush(1.0 + SYNC_DEBOUNCE_SECS + 0.01, Some(&local_layout))
        .unwrap();
    assert_eq!(put_ws, "ws-1");
    assert_eq!(req.base_revision, 1);

    // Stale PUT seq is ignored.
    assert_eq!(
        sync.apply_put_reply(
            "ws-1",
            put_seq + 10,
            Ok(Ok(LayoutDocument {
                workspace_id: "ws-1".into(),
                revision: 2,
                layout: Some(local_layout.clone()),
            })),
            1.5,
        ),
        PutOutcome::Ignored
    );

    // 409 conflict follows current web behaviour (bc9394d1): resaves the local layout as-is on server's newer revision.
    let remote = LayoutSyncOp::OpenSession {
        session_id: "s-remote".into(),
        tab_id: "t-remote".into(),
        group_id: "g-r".into(),
        split: false,
        target_group_id: None,
        now_ms: 1_002,
    }
    .apply(initial);
    let outcome = sync.apply_put_reply(
        "ws-1",
        put_seq,
        Ok(Err(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 5,
            layout: Some(remote),
        })),
        1.5,
    );
    let PutOutcome::RetryConflict {
        seq: retry_seq,
        request: retry_req,
        rebased,
        ..
    } = outcome
    else {
        panic!("expected RetryConflict");
    };
    assert_eq!(retry_req.base_revision, 5);
    assert!(find_tab_by_ref(&rebased, &TabKind::Session, "s-local").is_some());
    assert!(find_tab_by_ref(&rebased, &TabKind::Session, "s-remote").is_none());

    let saved = sync.apply_put_reply(
        "ws-1",
        retry_seq,
        Ok(Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 6,
            layout: Some(rebased.clone()),
        })),
        1.6,
    );
    assert_eq!(saved, PutOutcome::Saved(Some(rebased)));
    assert_eq!(sync.revision, 6);
}

#[test]
fn anchor_workspace_and_ws_event_ignore_and_server_reset() {
    let layout_sids: HashSet<String> = ["s1".into(), "foreign-worker".into()].into_iter().collect();
    // Foreign session inside anchored layout keeps anchor workspace.
    assert_eq!(
        resolve_layout_workspace_id(
            Some("ws-anchor"),
            Some("foreign-worker"),
            Some("ws-foreign"),
            &layout_sids
        )
        .as_deref(),
        Some("ws-anchor")
    );
    // Session outside anchored layout switches to its own workspace.
    assert_eq!(
        resolve_layout_workspace_id(
            Some("ws-anchor"),
            Some("other"),
            Some("ws-other"),
            &layout_sids
        )
        .as_deref(),
        Some("ws-other")
    );

    // `workspace_layout_changed` is ignored (parses as Event::Other).
    let msg =
        wire::parse(r#"{"kind":"event","type":"workspace_layout_changed","workspace_id":"ws-1"}"#)
            .unwrap();
    assert!(matches!(
        msg,
        wire::ServerMessage::Event(wire::Event::Other)
    ));

    // `reset_for_server` resets layout and layout_sync.
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state
        .servers
        .servers
        .push(mahcode_app::model::servers::Server {
            id: "srv-b".into(),
            name: "B".into(),
            base_url: "http://127.0.0.1:1".into(),
            ..Default::default()
        });
    state.layout = Some(create_default_session_layout("s1", "t1", "g1", 1_000));
    let _ = state.layout_sync.ensure_workspace(Some("ws-1"));
    state.apply(Reply::WorkspaceLayout {
        workspace_id: "ws-1".into(),
        seq: state.layout_sync.get_seq,
        result: Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 3,
            layout: state.layout.clone(),
        }),
    });
    assert!(state.layout_sync.ready);
    assert_eq!(state.switch_server_anyway("srv-b"), SwitchOutcome::Switched);
    assert!(state.layout.is_none());
    assert!(!state.layout_sync.ready);
    assert_eq!(state.layout_sync.workspace_id, None);
    let _ = Request::Bots;
}

#[test]
fn round_trip_preserves_all_kinds_unknown_kind_and_unknown_fields() {
    let raw = serde_json::json!({
        "workspace_id": "ws-1",
        "revision": 2,
        "layout": {
            "custom_root_field": true,
            "tabs": {
                "t-ses": { "id": "t-ses", "kind": "session", "ref": "s1", "created_at": 1000 },
                "t-term": { "id": "t-term", "kind": "terminal", "ref": "term-1", "title": "Term", "created_at": 1001 },
                "t-diff": { "id": "t-diff", "kind": "diff", "ref": "a.rs", "created_at": 1002 },
                "t-file": { "id": "t-file", "kind": "file", "ref": "b.rs", "created_at": 1003 },
                "t-mem": { "id": "t-mem", "kind": "memories", "ref": "memories", "created_at": 1004 },
                "t-auto": { "id": "t-auto", "kind": "automations", "ref": "automations", "created_at": 1005 },
                "t-unk": { "id": "t-unk", "kind": "canvas", "ref": "c1", "title": "Board", "created_at": 1006, "custom_tab_field": 42 }
            },
            "groups": {
                "g1": {
                    "id": "g1",
                    "tab_ids": ["t-ses", "t-term", "t-diff", "t-file", "t-mem", "t-auto", "t-unk"],
                    "active_tab_id": "t-ses",
                    "mru": ["t-ses"],
                    "custom_group_field": "keep"
                }
            },
            "root": { "type": "leaf", "group_id": "g1" },
            "active_group_id": "g1"
        }
    });
    let doc: LayoutDocument = serde_json::from_value(raw).unwrap();
    let edited = LayoutSyncOp::OpenSession {
        session_id: "s2".into(),
        tab_id: "t-s2".into(),
        group_id: "g1".into(),
        split: false,
        target_group_id: None,
        now_ms: 2000,
    }
    .apply(doc.layout.unwrap());
    let serialized = serde_json::to_value(&edited).unwrap();
    assert_eq!(serialized["custom_root_field"], true);
    assert_eq!(serialized["groups"]["g1"]["custom_group_field"], "keep");
    assert_eq!(serialized["tabs"]["t-unk"]["kind"], "canvas");
    assert_eq!(serialized["tabs"]["t-unk"]["custom_tab_field"], 42);
    assert_eq!(serialized["tabs"]["t-term"]["kind"], "terminal");
    assert_eq!(serialized["tabs"]["t-diff"]["kind"], "diff");
    assert_eq!(serialized["tabs"]["t-file"]["kind"], "file");
    assert_eq!(serialized["tabs"]["t-mem"]["kind"], "memories");
    assert_eq!(serialized["tabs"]["t-auto"]["kind"], "automations");
    assert_eq!(serialized["tabs"]["t-s2"]["ref"], "s2");
}

#[test]
fn no_put_after_failed_load_or_on_workspace_switch() {
    let mut sync = LayoutSync::default();
    let (ws, seq) = sync.ensure_workspace(Some("ws-1")).unwrap();
    assert_eq!(ws, "ws-1");

    // Failed GET leaves ready=false; subsequent edits do not trigger a PUT.
    assert!(
        sync.apply_get_reply("ws-1", seq, Err("500".into()), Some("s1"), 1000, 1.0)
            .is_none()
    );
    assert!(!sync.ready);
    sync.record_op(LayoutSyncOp::CloseFocused, 1.0);
    let dummy = create_default_session_layout("s1", "t1", "g1", 1000);
    assert!(sync.poll_flush(10.0, Some(&dummy)).is_none());

    // Switching workspace and receiving an existing layout does NOT mark dirty / write anything.
    let (_ws2, seq2) = sync.ensure_workspace(Some("ws-2")).unwrap();
    let loaded = sync
        .apply_get_reply(
            "ws-2",
            seq2,
            Ok(LayoutDocument {
                workspace_id: "ws-2".into(),
                revision: 4,
                layout: Some(dummy.clone()),
            }),
            Some("s1"),
            1000,
            2.0,
        )
        .unwrap();
    assert!(sync.ready);
    assert!(!sync.dirty);
    assert!(sync.poll_flush(10.0, Some(&loaded)).is_none());
}
