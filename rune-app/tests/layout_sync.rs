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
    LayoutDocument, PutLayoutRequest, TabKind, WorkspaceLayout, create_default_session_layout,
    find_tab_by_ref,
};
use mahcode_app::model::wire;
use mahcode_app::ui::{Reply, Request, State, SwitchOutcome};

#[derive(Default)]
struct ServerState {
    requests: Vec<(String, String, String)>,
    next_put_conflict: Option<LayoutDocument>,
    doc: Option<LayoutDocument>,
}

fn read_http_request(stream: &mut std::net::TcpStream) -> Option<(String, String, String)> {
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
    };

    let head = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    let content_length = lines
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);

    while raw.len() < header_end + content_length {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let body_end = (header_end + content_length).min(raw.len());
    let body = String::from_utf8_lossy(&raw[header_end..body_end]).into_owned();
    Some((method, path, body))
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
            let Some((method, path, body)) = read_http_request(&mut stream) else {
                continue;
            };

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
fn split_write_headers_then_body_succeeds() {
    let initial = create_default_session_layout("s1", "t1", "g1", 1_000);
    let (base, state) = start_fake_server(LayoutDocument {
        workspace_id: "ws-1".into(),
        revision: 1,
        layout: Some(initial.clone()),
    });
    let addr = base.trim_start_matches("http://");
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let payload = serde_json::to_string(&PutLayoutRequest {
        base_revision: 1,
        layout: initial,
    })
    .unwrap();
    let headers = format!(
        "PUT /api/workspaces/ws-1/layout HTTP/1.1\r\nHost: {addr}\r\ncontent-length: {}\r\nContent-Type: application/json\r\n\r\n",
        payload.len()
    );
    stream.write_all(headers.as_bytes()).unwrap();
    stream.flush().unwrap();
    thread::sleep(Duration::from_millis(20));
    stream.write_all(payload.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    assert!(
        resp.starts_with("HTTP/1.1 200"),
        "unexpected response: {resp}"
    );
    let guard = state.lock().unwrap();
    assert_eq!(guard.doc.as_ref().unwrap().revision, 2);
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
                "t-ses": { "id": "t-ses", "kind": "session", "ref": "s1", "created_at": 1000.5 },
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
            "root": {
                "type": "split",
                "dir": "row",
                "ratio": 0.5,
                "custom_split_field": "keep-split",
                "a": { "type": "leaf", "group_id": "g1", "custom_leaf_field": 7 },
                "b": { "type": "stack", "custom_node_field": "future-node" }
            },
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
    assert_eq!(serialized["tabs"]["t-ses"]["created_at"], 1000.5);
    assert_eq!(serialized["groups"]["g1"]["custom_group_field"], "keep");
    assert_eq!(serialized["root"]["custom_split_field"], "keep-split");
    assert_eq!(serialized["root"]["a"]["custom_leaf_field"], 7);
    assert_eq!(serialized["root"]["b"]["type"], "stack");
    assert_eq!(serialized["root"]["b"]["custom_node_field"], "future-node");
    assert_eq!(serialized["tabs"]["t-unk"]["kind"], "canvas");
    assert_eq!(serialized["tabs"]["t-unk"]["custom_tab_field"], 42);
    assert_eq!(serialized["tabs"]["t-term"]["kind"], "terminal");
    assert_eq!(serialized["tabs"]["t-diff"]["kind"], "diff");
    assert_eq!(serialized["tabs"]["t-file"]["kind"], "file");
    assert_eq!(serialized["tabs"]["t-mem"]["kind"], "memories");
    assert_eq!(serialized["tabs"]["t-auto"]["kind"], "automations");
    assert_eq!(serialized["tabs"]["t-s2"]["ref"], "s2");

    // PinnedTabItem preserves unknown kind, null ref/kind, and extra fields through PUT body.
    let pinned_raw = serde_json::json!([
        { "id": "pin:session:s1", "kind": "session", "ref": "s1", "workspace_id": "ws-1", "extraPin": 99 },
        { "id": "pin:canvas:c1", "kind": "canvas", "ref": "c1", "label": "Future" },
        { "id": "pin:null", "kind": null, "ref": null, "customOnly": true }
    ]);
    let pinned: Vec<mahcode_app::model::sidebar::types::PinnedTabItem> =
        serde_json::from_value(pinned_raw.clone()).unwrap();
    let put_json = serde_json::json!({ "pinned_tabs": pinned });
    assert_eq!(put_json["pinned_tabs"], pinned_raw);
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

#[test]
fn state_no_put_on_workspace_load_and_m1_m2_m3_m4_m10() {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(mahcode_app::model::overview::api::Data::Sessions(vec![
            mahcode_app::model::overview::types::Session {
                id: "s1".into(),
                workspace_id: Some("ws-1".into()),
                project_id: "p1".into(),
                title: Some("S1".into()),
                status: "idle".into(),
                ..Default::default()
            },
            mahcode_app::model::overview::types::Session {
                id: "s2".into(),
                workspace_id: Some("ws-1".into()),
                project_id: "p1".into(),
                title: Some("S2".into()),
                status: "idle".into(),
                ..Default::default()
            },
        ])),
    );
    let (_ws, get_seq) = state.layout_sync.ensure_workspace(Some("ws-1")).unwrap();
    while rx.try_recv().is_ok() {}

    let initial = create_default_session_layout("s1", "t1", "g1", 1_000);
    state.apply(Reply::WorkspaceLayout {
        workspace_id: "ws-1".into(),
        seq: get_seq,
        result: Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 1,
            layout: Some(initial),
        }),
    });
    let mut rune_tx = rune::Tx::at(5.0);
    mahcode_app::ui::poll(&mut state, 5.0, &mut rune_tx);
    while let Ok(req) = rx.try_recv() {
        assert!(
            !matches!(req, Request::SaveWorkspaceLayout { .. }),
            "loading workspace layout must not emit PUT"
        );
    }

    // M3: pin s1 so opening s2 keeps s1 as a tab, then cycle_tab + close_managed.
    state.sidebar.store.ui_state_loaded = true;
    state.pin_session("s1", None);
    state.open_managed("s2");
    assert_eq!(state.focused_session_id(), Some("s2"));
    assert!(state.layout_sync.dirty);
    state.cycle_tab(1);
    assert_eq!(state.focused_session_id(), Some("s1"));
    state.open_managed("s2");
    state.close_managed();
    // M10: close_managed closed s2 and focused back on session s1.
    assert_eq!(state.focused_session_id(), Some("s1"));
    assert!(
        state
            .layout
            .as_ref()
            .is_some_and(|l| find_tab_by_ref(l, &TabKind::Session, "s2").is_none())
    );

    // M1: closing last tab keeps Some(empty_layout) and flushes layout: Some(...).
    let t1_id = find_tab_by_ref(state.layout.as_ref().unwrap(), &TabKind::Session, "s1")
        .unwrap()
        .0
        .to_owned();
    state.close_layout_tab(&t1_id);
    assert!(state.layout.is_some());
    assert_eq!(state.layout.as_ref().unwrap().tabs.len(), 0);
    mahcode_app::ui::poll(&mut state, 10.0, &mut rune_tx);
    let mut saw_some_put = false;
    while let Ok(req) = rx.try_recv() {
        if let Request::SaveWorkspaceLayout { request, .. } = req {
            assert!(request.layout.tabs.is_empty());
            saw_some_put = true;
        }
    }
    assert!(
        saw_some_put,
        "M1: closing last tab must flush Some(empty_layout)"
    );

    // M2: RetryConflict leaves state.layout untouched; Saved(Some) applies focus.
    let put_seq = state.layout_sync.put_seq;
    let layout_before_conflict = state.layout.clone();
    let remote = create_default_session_layout("s2", "t2", "g2", 2_000);
    state.apply(Reply::WorkspaceLayoutSaved {
        workspace_id: "ws-1".into(),
        seq: put_seq,
        result: Ok(Err(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 3,
            layout: Some(remote),
        })),
    });
    assert_eq!(state.layout, layout_before_conflict);
    let retry_seq = state.layout_sync.put_seq;
    assert!(retry_seq > put_seq);
    let resolved = create_default_session_layout("s2", "t2", "g2", 2_500);
    state.apply(Reply::WorkspaceLayoutSaved {
        workspace_id: "ws-1".into(),
        seq: retry_seq,
        result: Ok(Ok(LayoutDocument {
            workspace_id: "ws-1".into(),
            revision: 4,
            layout: Some(resolved),
        })),
    });
    assert_eq!(state.focused_session_id(), Some("s2"));
}

#[test]
fn m7_m8_pinned_tabs_preserve_and_origin_scoped_rollback() {
    use mahcode_app::model::settings::types::{
        Refusal, Reply as PrefReply, StampedReply, UiStateSaveOrigin,
    };
    use mahcode_app::model::sidebar::types::{PinnedTabItem, UiState};

    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.sidebar.store.ui_state_loaded = true;
    let local_pin = PinnedTabItem {
        id: "pin:session:s-local".into(),
        kind: Some("session".into()),
        target: Some("s-local".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    };
    state.sidebar.store.ui_state.pinned_tabs = vec![local_pin];
    state.tab_ui.confirmed_pinned_tabs = Some(state.sidebar.store.ui_state.pinned_tabs.clone());
    state.tab_ui.pinned_sync_due = Some(2.0);
    state.sidebar.store.ui_state.prefs.sidebar.collapsed = vec!["w1".into()];
    state.app_settings.confirmed_sidebar_prefs =
        Some(state.sidebar.store.ui_state.prefs.sidebar.clone());
    state.sidebar.store.ui_state.prefs.usage.mode =
        mahcode_app::model::sidebar::types::UsageMode::Used;
    state.app_settings.ui_state_saved_usage =
        Some(state.sidebar.store.ui_state.prefs.usage.clone());

    // M7: GET/snapshot while pinned_sync_due.is_some() preserves local pinned_tabs.
    let incoming = UiState {
        revision: 2,
        pinned_tabs: vec![PinnedTabItem {
            id: "pin:session:s-stale".into(),
            kind: Some("session".into()),
            target: Some("s-stale".into()),
            title: None,
            workspace_id: Some("ws-1".into()),
            project_id: None,
            extra: Default::default(),
        }],
        ..UiState::default()
    };
    state.apply(Reply::BotOrder(Ok(incoming)));
    assert_eq!(state.pinned_tabs().len(), 1);
    assert_eq!(state.pinned_tabs()[0].target_str(), "s-local");

    // M8: rollback on Tabs error restores only pinned_tabs, keeping sidebar & usage edits.
    state.tab_ui.confirmed_pinned_tabs = Some(vec![PinnedTabItem {
        id: "pin:session:s-local".into(),
        kind: Some("session".into()),
        target: Some("s-local".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    }]);
    state.sidebar.store.ui_state.prefs.sidebar.collapsed = vec!["w2".into()];
    state.sidebar.store.ui_state.prefs.usage.mode =
        mahcode_app::model::sidebar::types::UsageMode::Left;
    state.sidebar.store.ui_state.pinned_tabs = vec![PinnedTabItem {
        id: "pin:session:s-bad".into(),
        kind: Some("session".into()),
        target: Some("s-bad".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    }];
    state.tab_ui.pinned_sync_due = None;
    state.tab_ui.pinned_in_flight = true;
    state.apply_preferences(StampedReply {
        generation: 0,
        reply: PrefReply::UiStateSaved {
            origin: UiStateSaveOrigin::Tabs,
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "500".into(),
            }),
        },
    });
    assert!(!state.tab_ui.pinned_in_flight);
    assert_eq!(state.pinned_tabs()[0].target_str(), "s-local");
    assert_eq!(
        state.sidebar.store.ui_state.prefs.sidebar.collapsed,
        vec!["w2".to_owned()]
    );
    assert_eq!(
        state.sidebar.store.ui_state.prefs.usage.mode,
        mahcode_app::model::sidebar::types::UsageMode::Left
    );
}

#[test]
fn m8_409_retries_once_then_rolls_back() {
    use mahcode_app::model::settings::types::{
        Command, Refusal, Reply as PrefReply, StampedReply, UiStateSaveOrigin,
    };
    use mahcode_app::model::sidebar::types::{PinnedTabItem, UiState};

    let (tx, rx) = mpsc::channel();
    let (pref_tx, pref_rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.preferences.connect(pref_tx);
    state.sidebar.store.ui_state_loaded = true;
    state.tab_ui.confirmed_pinned_tabs = Some(vec![PinnedTabItem {
        id: "pin:session:s-confirmed".into(),
        kind: Some("session".into()),
        target: Some("s-confirmed".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    }]);
    state.sidebar.store.ui_state.pinned_tabs = vec![PinnedTabItem {
        id: "pin:session:s-new".into(),
        kind: Some("session".into()),
        target: Some("s-new".into()),
        title: None,
        workspace_id: Some("ws-1".into()),
        project_id: None,
        extra: Default::default(),
    }];
    state.tab_ui.pinned_in_flight = true;
    while rx.try_recv().is_ok() {}

    // First 409 triggers GET ui-state (Request::BotOrder) without rolling back local pins.
    state.apply_preferences(StampedReply {
        generation: 0,
        reply: PrefReply::UiStateSaved {
            origin: UiStateSaveOrigin::Tabs,
            result: Err(Refusal {
                status: 409,
                code: None,
                message: "conflict".into(),
            }),
        },
    });
    assert!(state.tab_ui.pinned_409_retry_pending);
    assert_eq!(state.pinned_tabs()[0].target_str(), "s-new");
    let mut saw_get = false;
    while let Ok(req) = rx.try_recv() {
        if matches!(req, Request::BotOrder) {
            saw_get = true;
        }
    }
    assert!(saw_get, "409 must trigger GET ui-state before retry");

    // Incoming GET at revision 5 preserves s-new and retries PUT once at base_revision 5.
    let incoming = UiState {
        revision: 5,
        pinned_tabs: vec![PinnedTabItem {
            id: "pin:session:s-confirmed".into(),
            kind: Some("session".into()),
            target: Some("s-confirmed".into()),
            title: None,
            workspace_id: Some("ws-1".into()),
            project_id: None,
            extra: Default::default(),
        }],
        ..UiState::default()
    };
    state.apply(Reply::BotOrder(Ok(incoming)));
    assert!(!state.tab_ui.pinned_409_retry_pending);
    assert!(state.tab_ui.pinned_in_flight);
    let retry_cmd = pref_rx.try_recv().expect("expected 409 retry PUT");
    assert!(matches!(
        retry_cmd.command,
        Command::PutUiState {
            base_revision: 5,
            origin: UiStateSaveOrigin::Tabs,
            ..
        }
    ));

    // A second 409 does not loop; it rolls back to confirmed_pinned_tabs.
    state.apply_preferences(StampedReply {
        generation: 0,
        reply: PrefReply::UiStateSaved {
            origin: UiStateSaveOrigin::Tabs,
            result: Err(Refusal {
                status: 409,
                code: None,
                message: "conflict again".into(),
            }),
        },
    });
    assert!(!state.tab_ui.pinned_in_flight);
    assert_eq!(state.pinned_tabs()[0].target_str(), "s-confirmed");
}

fn sessions_in(entries: &[(&str, &str)]) -> mahcode_app::model::overview::api::Data {
    mahcode_app::model::overview::api::Data::Sessions(
        entries
            .iter()
            .map(|(id, ws)| mahcode_app::model::overview::types::Session {
                id: (*id).into(),
                workspace_id: Some((*ws).into()),
                project_id: "p1".into(),
                title: Some((*id).into()),
                status: "idle".into(),
                ..Default::default()
            })
            .collect(),
    )
}

fn loaded(ws: &str, seq: u64, layout: WorkspaceLayout) -> Reply {
    Reply::WorkspaceLayout {
        workspace_id: ws.into(),
        seq,
        result: Ok(LayoutDocument {
            workspace_id: ws.into(),
            revision: 1,
            layout: Some(layout),
        }),
    }
}

/// The `(workspace, seq)` of the last layout GET asked, and every PUT asked.
type Puts = Vec<(String, WorkspaceLayout)>;

fn asked(rx: &mpsc::Receiver<Request>) -> (Option<(String, u64)>, Puts) {
    let (mut get, mut puts) = (None, Vec::new());
    while let Ok(req) = rx.try_recv() {
        match req {
            Request::WorkspaceLayout { workspace_id, seq } => get = Some((workspace_id, seq)),
            Request::SaveWorkspaceLayout {
                workspace_id,
                request,
                ..
            } => puts.push((workspace_id, request.layout)),
            _ => {}
        }
    }
    (get, puts)
}

fn session_tabs(layout: &WorkspaceLayout) -> Vec<&str> {
    let mut refs: Vec<&str> = layout.tabs.values().map(|t| t.ref_id.as_str()).collect();
    refs.sort();
    refs
}

#[test]
fn a_chat_of_another_workspace_opens_in_that_workspaces_layout() {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(sessions_in(&[
            ("s1", "ws-1"),
            ("s2", "ws-2"),
            ("s3", "ws-2"),
        ])),
    );
    state.open_managed("s1");
    let (get, _) = asked(&rx);
    let (ws, seq) = get.expect("layout GET for ws-1");
    assert_eq!(ws, "ws-1");
    let first = create_default_session_layout("s1", "t1", "g1", 1_000);
    state.apply(loaded("ws-1", seq, first));
    // An unsent change is written to ws-1 on the way out.
    state.cycle_tab(1);

    state.open_managed("s2");
    assert_eq!(state.focused_session_id(), Some("s2"));
    let (get, puts) = asked(&rx);
    assert!(
        puts.iter()
            .all(|(ws, l)| ws == "ws-1" && session_tabs(l) == ["s1"])
    );
    assert!(!puts.is_empty(), "pending change flushed before the switch");
    let (ws, seq) = get.expect("layout GET for ws-2");
    assert_eq!(ws, "ws-2");

    // ws-2 was saved with another chat in front: the picked one stays in front of it.
    let second = create_default_session_layout("s3", "t3", "g3", 2_000);
    state.apply(loaded("ws-2", seq, second));
    assert_eq!(state.focused_session_id(), Some("s2"));
    assert_eq!(state.layout_sync.workspace_id.as_deref(), Some("ws-2"));
    let mut rune_tx = rune::Tx::at(10.0);
    mahcode_app::ui::poll(&mut state, 10.0, &mut rune_tx);
    let (_, puts) = asked(&rx);
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].0, "ws-2");
    assert!(!session_tabs(&puts[0].1).contains(&"s1"));
}

#[test]
fn picks_still_work_after_a_failed_layout_load() {
    let (tx, rx) = mpsc::channel();
    let mut state = State::new("test".into(), tx);
    state.overview.store.apply(
        &mahcode_app::model::overview::api::Want::Sessions,
        Ok(sessions_in(&[("s1", "ws-1"), ("s2", "ws-1")])),
    );
    state.open_managed("s1");
    let (ws, seq) = asked(&rx).0.unwrap();
    state.apply(Reply::WorkspaceLayout {
        workspace_id: ws,
        seq,
        result: Err("500".into()),
    });
    assert_eq!(state.focused_session_id(), Some("s1"));
    state.open_session_in_preview("s2");
    assert_eq!(state.focused_session_id(), Some("s2"));
    let mut rune_tx = rune::Tx::at(10.0);
    mahcode_app::ui::poll(&mut state, 10.0, &mut rune_tx);
    assert!(
        asked(&rx).1.is_empty(),
        "nothing is saved over an unread layout"
    );
}
