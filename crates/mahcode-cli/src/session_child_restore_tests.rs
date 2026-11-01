use super::*;
use mahcode_core::{SessionId, SessionStatus};
use mahcode_server::{DaemonConfig, SessionRecord, start_server};
use mahcode_tui::{App, SubagentInfo, TranscriptItem};
use serde_json::json;
use std::time::Duration;
use tokio::net::TcpListener;

async fn test_daemon() -> (String, tokio::sync::oneshot::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind port");
    let port = listener.local_addr().expect("read port").port();
    drop(listener);
    let dir = std::env::temp_dir().join(format!(
        "mahcode-child-catalog-{}-{}",
        std::process::id(),
        port
    ));
    std::fs::create_dir_all(&dir).expect("create daemon test directory");
    let (shutdown, receiver) = tokio::sync::oneshot::channel();
    let config = DaemonConfig {
        host: "127.0.0.1".to_string(),
        port,
        pid_file: dir.join("daemon.pid"),
        db_path: dir.join("daemon.db"),
        transcripts_dir: dir.join("transcripts"),
        models: Default::default(),
        default_model: None,
        max_provider_retries: 10,
    };
    tokio::spawn(async move {
        let _ = start_server(config, Some(receiver), None, None).await;
    });
    let base_url = format!("http://127.0.0.1:{port}");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if crate::daemon_mgr::check_daemon_health("127.0.0.1", port)
            .await
            .unwrap_or(false)
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "daemon did not start");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    (base_url, shutdown)
}

fn child_record(
    id: SessionId,
    parent_id: SessionId,
    agent: &str,
    title: &str,
    status: &str,
) -> SessionRecord {
    serde_json::from_value(json!({
        "id": id,
        "project_id": "project",
        "parent_session_id": parent_id,
        "agent": agent,
        "title": title,
        "status": status,
        "selected_model": null,
        "created_at": "2025-01-01T00:00:00Z",
        "updated_at": "2025-01-01T00:00:01Z"
    }))
    .expect("session record deserializes")
}

#[test]
fn child_catalog_restores_live_and_finished_parent_cards_idempotently() {
    let parent_id = SessionId::new();
    let running_id = SessionId::new();
    let finished_id = SessionId::new();
    let unrelated_id = SessionId::new();
    let mut app = App::new();

    restore_child_summaries(
        &mut app,
        parent_id,
        vec![
            child_record(
                running_id,
                parent_id,
                "typescript-coder",
                "Todo persistence",
                "running",
            ),
            child_record(
                finished_id,
                parent_id,
                "rust-reviewer",
                "Review changes",
                "completed",
            ),
            child_record(unrelated_id, unrelated_id, "other", "Other task", "running"),
        ],
    );

    assert_eq!(app.subagents.len(), 2);
    assert!(app.subagent_views[&running_id].is_running);
    assert!(!app.subagent_views[&finished_id].is_running);
    restore_child_summaries(
        &mut app,
        parent_id,
        vec![
            child_record(
                running_id,
                parent_id,
                "typescript-coder",
                "Todo persistence",
                "running",
            ),
            // A stale catalog refresh must not regress terminal child state.
            child_record(
                finished_id,
                parent_id,
                "rust-reviewer",
                "Review changes",
                "running",
            ),
        ],
    );
    assert_eq!(app.subagents.len(), 2);
    assert_eq!(
        app.subagents
            .iter()
            .find(|child| child.session_id == finished_id)
            .map(|child| child.status.as_str()),
        Some("completed")
    );
}

#[test]
fn terminal_parent_snapshot_settles_restored_live_run_state() {
    let session_id = SessionId::new();
    let child_id = SessionId::new();
    let mut app = App::new();
    app.active_session_id = Some(session_id);
    app.is_running = true;
    app.subagents.push(SubagentInfo {
        session_id: child_id,
        agent: "typescript-coder".into(),
        status: "running".into(),
    });
    let revision = app.session_view_revision();

    apply_history_snapshot(
        &mut app,
        session_id,
        revision,
        HistoryLoadKind::SessionSwitch,
        SessionHistorySnapshot {
            messages: Vec::new(),
            children: vec![child_record(
                child_id,
                session_id,
                "typescript-coder",
                "Todo persistence",
                "completed",
            )],
            parent_status: Some(SessionStatus::Idle),
        },
    );

    assert!(!app.is_running);
    assert_eq!(app.subagents[0].status, "completed");
    assert!(app.transcript.items().iter().any(|item| matches!(
        item,
        TranscriptItem::Assistant { tools, .. }
            if tools.iter().any(|tool| tool.subagent_session_id == Some(child_id))
    )));
}

#[tokio::test(flavor = "multi_thread")]
async fn history_reload_discovers_child_record_before_parent_tool_result() {
    let (base_url, _shutdown) = test_daemon().await;
    let parent_id = super::super::resolve_or_create_session(&base_url)
        .await
        .expect("parent session resolves");
    let client = reqwest::Client::new();
    let parent: SessionRecord = client
        .get(format!("{base_url}/api/sessions/{parent_id}"))
        .send()
        .await
        .expect("parent request succeeds")
        .json()
        .await
        .expect("parent record decodes");
    let child: SessionRecord = client
        .post(format!("{base_url}/api/sessions"))
        .json(&json!({
            "project_id": parent.project_id,
            "parent_session_id": parent_id,
            "agent": "typescript-coder",
            "title": "Todo persistence"
        }))
        .send()
        .await
        .expect("child request succeeds")
        .json()
        .await
        .expect("child record decodes");

    let snapshot =
        super::super::session_switch::load_session_history(&client, &base_url, parent_id)
            .await
            .expect("parent history and children load");
    assert!(snapshot.messages.is_empty());
    assert_eq!(snapshot.children.len(), 1);
    assert_eq!(snapshot.children[0].id, child.id);
    assert_eq!(
        snapshot.children[0].title.as_deref(),
        Some("Todo persistence")
    );
}
