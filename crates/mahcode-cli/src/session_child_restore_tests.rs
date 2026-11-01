use super::*;
use chrono::{Duration as ChronoDuration, Utc};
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
fn restored_child_cards_keep_catalog_model_and_elapsed_time() {
    let parent_id = SessionId::new();
    let running_id = SessionId::new();
    let completed_id = SessionId::new();
    let now = Utc::now();
    let mut running = child_record(
        running_id,
        parent_id,
        "typescript-coder",
        "Running work",
        "running",
    );
    running.selected_model = Some("provider/child-model".into());
    running.created_at = now - ChronoDuration::seconds(65);
    running.updated_at = now;
    let mut completed = child_record(
        completed_id,
        parent_id,
        "rust-reviewer",
        "Finished work",
        "completed",
    );
    completed.selected_model = Some("provider/review-model".into());
    completed.created_at = now - ChronoDuration::seconds(90);
    completed.updated_at = now - ChronoDuration::seconds(64);

    let mut app = App::new();
    restore_child_summaries(&mut app, parent_id, vec![running, completed]);

    let card = |child_id| {
        app.transcript
            .items()
            .iter()
            .find_map(|item| match item {
                TranscriptItem::Assistant { tools, .. } => tools
                    .iter()
                    .find(|tool| tool.subagent_session_id == Some(child_id)),
                _ => None,
            })
            .expect("restored child card exists")
    };
    let running_card = card(running_id);
    assert_eq!(
        running_card.subagent_model_id.as_deref(),
        Some("provider/child-model")
    );
    assert!(!running_card.completed);
    assert!(running_card.subagent_started_at.is_some());
    assert!(
        running_card
            .subagent_duration()
            .is_some_and(|duration| { (64..=66).contains(&duration.as_secs()) })
    );

    let completed_card = card(completed_id);
    assert_eq!(
        completed_card.subagent_model_id.as_deref(),
        Some("provider/review-model")
    );
    assert!(completed_card.completed);
    assert_eq!(
        completed_card.subagent_elapsed,
        Some(Duration::from_secs(26))
    );
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(
        card(completed_id).subagent_elapsed,
        Some(Duration::from_secs(26))
    );
}

#[test]
fn completed_catalog_duration_overrides_a_stale_running_timer() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.restore_child_summary_with_metadata(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("Work".into()),
        Some("provider/model".into()),
        Some(Duration::from_secs(90)),
    );
    app.restore_child_summary_with_metadata(
        child_id,
        "typescript-coder".into(),
        "completed".into(),
        Some("Work".into()),
        Some("provider/model".into()),
        Some(Duration::from_secs(26)),
    );

    let card = app
        .transcript
        .items()
        .iter()
        .find_map(|item| match item {
            TranscriptItem::Assistant { tools, .. } => tools
                .iter()
                .find(|tool| tool.subagent_session_id == Some(child_id)),
            _ => None,
        })
        .expect("restored child card exists");
    assert_eq!(card.subagent_elapsed, Some(Duration::from_secs(26)));
    assert_eq!(
        app.subagent_views[&child_id].subagent_elapsed,
        Some(Duration::from_secs(26))
    );
    assert_eq!(app.subagent_views[&child_id].subagent_started_at, None);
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
