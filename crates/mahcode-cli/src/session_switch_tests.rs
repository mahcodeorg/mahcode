use mahcode_core::SessionId;
use mahcode_tui::WsServerMessage;

use super::{HistoryLoadKind, history_refresh_after_subscribe, sync_workspace};

#[test]
fn history_refresh_waits_for_ack_of_the_active_session() {
    let active = SessionId::new();
    let other = SessionId::new();
    let matching_ack = WsServerMessage::Subscribed {
        session_id: Some(active),
    };
    let stale_ack = WsServerMessage::Subscribed {
        session_id: Some(other),
    };

    assert_eq!(
        history_refresh_after_subscribe(&matching_ack, Some(active)),
        Some(active)
    );
    assert_eq!(
        history_refresh_after_subscribe(&stale_ack, Some(active)),
        None
    );
    assert_eq!(history_refresh_after_subscribe(&matching_ack, None), None);
}

#[test]
fn post_subscribe_reconciliation_does_not_subscribe_again() {
    assert!(HistoryLoadKind::SessionSwitch.sends_subscribe_after_load());
    assert!(!HistoryLoadKind::PostSubscribeReconciliation.sends_subscribe_after_load());
}

#[test]
fn idle_event_refreshes_full_persisted_turn_for_the_active_session() {
    let active = SessionId::new();
    let idle = WsServerMessage::Event(mahcode_core::SystemEvent::SessionStatusChanged {
        session_id: active,
        status: mahcode_core::SessionStatus::Idle,
    });
    assert_eq!(
        history_refresh_after_subscribe(&idle, Some(active)),
        Some(active)
    );
    assert_eq!(
        history_refresh_after_subscribe(&idle, Some(SessionId::new())),
        None
    );
}

#[test]
fn workspace_sync_uses_selected_project_and_drops_stale_branch() {
    let mut app = mahcode_tui::App::new();
    app.cwd = "/old/workspace".into();
    app.git_branch = "old-branch".into();
    let project = std::env::temp_dir().join(format!("mahcode-missing-{}", SessionId::new()));
    let project = project.to_string_lossy().into_owned();

    sync_workspace(&mut app, &project);

    assert_eq!(app.cwd, project);
    assert!(app.git_branch.is_empty());
}

#[test]
fn delayed_idle_history_is_invalidated_by_a_new_local_turn() {
    let mut app = mahcode_tui::App::new();
    let captured = app.history_input_generation();
    app.mark_local_parent_turn();
    assert!(super::history_input_changed(&app, captured));
    assert!(!super::history_input_changed(
        &app,
        app.history_input_generation()
    ));
}

#[test]
fn status_change_during_history_read_requires_retry() {
    let make = |status: &str, changed: &str| -> mahcode_server::SessionRecord {
        serde_json::from_value(serde_json::json!({
            "id": SessionId::new(), "project_id": "p", "parent_session_id": null,
            "agent": "coder", "title": null, "status": status, "selected_model": null,
            "created_at": "2026-11-01T10:00:00Z", "updated_at": changed,
            "status_changed_at": changed
        }))
        .unwrap()
    };
    let running = make("running", "2026-11-01T10:00:01Z");
    let idle = make("idle", "2026-11-01T10:00:02Z");
    assert!(!super::parent_status_stable(Some(&running), Some(&idle)));
    let mut completed_new_turn = idle.clone();
    completed_new_turn.status_changed_at =
        Some(idle.status_changed_at.unwrap() + chrono::Duration::seconds(1));
    assert!(!super::parent_status_stable(
        Some(&idle),
        Some(&completed_new_turn)
    ));
    assert!(super::parent_status_stable(Some(&idle), Some(&idle)));
}

#[tokio::test]
async fn loader_retries_http_failure_and_mid_fetch_completion() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let session = SessionId::new();
    let message_id = mahcode_core::MessageId::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        // Failure; then running -> stale messages -> idle; then idle -> full messages -> idle.
        for step in 0..7 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 4096];
            let size = stream.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..size]);
            let is_messages = request.lines().next().unwrap().contains("/messages");
            let running = step == 1;
            let status = if running { "running" } else { "idle" };
            let changed = if running {
                "2026-11-01T10:00:01Z"
            } else {
                "2026-11-01T10:00:02Z"
            };
            let body = if step == 0 {
                "failure".to_string()
            } else if is_messages {
                if step == 2 {
                    "[]".into()
                } else {
                    serde_json::json!([{
                    "id": message_id, "session_id": session, "role": "assistant", "content": "finished",
                    "thinking": null, "token_usage": null, "created_at": "2026-11-01T10:00:02Z", "tool_calls": []
                }]).to_string()
                }
            } else {
                serde_json::json!([{
                "id": session, "project_id": "p", "parent_session_id": null, "agent": "coder", "title": null,
                "status": status, "selected_model": null, "created_at": "2026-11-01T10:00:00Z",
                "updated_at": changed, "status_changed_at": changed
            }]).to_string()
            };
            let code = if step == 0 {
                "503 Service Unavailable"
            } else {
                "200 OK"
            };
            let response = format!(
                "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let snapshot = super::load_session_history(
        &reqwest::Client::new(),
        &format!("http://{address}"),
        session,
    )
    .await
    .unwrap();
    assert_eq!(snapshot.messages.len(), 1);
    assert_eq!(snapshot.messages[0].content, "finished");
    assert_eq!(
        snapshot.parent_status,
        Some(mahcode_core::SessionStatus::Idle)
    );
    server.await.unwrap();
}
