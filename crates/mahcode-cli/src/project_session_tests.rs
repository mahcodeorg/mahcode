use super::*;
use chrono::{Duration, Utc};
use mahcode_core::SessionStatus;

fn session(project: &str, parent: Option<SessionId>, minutes_ago: i64) -> SessionRecord {
    let time = Utc::now() - Duration::minutes(minutes_ago);
    SessionRecord {
        quota_blocked: None,
        id: SessionId::new(),
        project_id: project.into(),
        parent_session_id: parent,
        agent: "Code".into(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        model_selected_at: None,
        last_outcome: None,
        inference_session_id: None,
        created_at: time,
        updated_at: time,
        status_changed_at: None,
        pinned_at: None,
        archived_at: None,
        ttl_seconds: None,
        automation_id: None,
        external_model: None,
        external_synced_at: None,
        working_dir: None,
        last_engine: None,
        migration_strategy: None,
        migration_summary_model: None,
        owner_session_id: None,
        hidden: false,
        permission_mode: None,
        workspace_id: None,
        last_read_at: None,
        unread: false,
        attention: None,
    }
}

#[test]
fn restore_last_viewed_per_project_and_reject_stale_or_child_sessions() {
    let dir = std::env::temp_dir().join(format!("mahcode-viewed-{}", SessionId::new()));
    let a = session("a", None, 10);
    let b = session("a", None, 5);
    let child = session("a", Some(b.id), 0);
    let other = session("b", None, 0);
    let sessions = vec![a.clone(), b.clone(), child.clone(), other.clone()];
    let project_a = Path::new("/example/a");
    let project_b = Path::new("/example/b");
    write_last_viewed(&dir, project_a, a.id).unwrap();
    write_last_viewed(&dir, project_b, other.id).unwrap();
    assert_eq!(
        select_session(&sessions, "a", read_last_viewed(&dir, project_a)),
        Some(a.id)
    );
    assert_eq!(
        select_session(&sessions, "b", read_last_viewed(&dir, project_b)),
        Some(other.id)
    );
    assert_eq!(
        select_session(&sessions[1..], "a", read_last_viewed(&dir, project_a)),
        Some(b.id)
    );
    assert_eq!(select_session(&sessions, "a", Some(child.id)), Some(b.id));
    assert_eq!(select_session(&sessions, "a", Some(other.id)), Some(b.id));
    assert_eq!(select_session(&sessions, "missing", None), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn create_session_for_project_dir_scopes_to_provided_dir_and_falls_back_to_cwd() {
    use mahcode_server::{DaemonConfig, start_server};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let test_dir = std::env::temp_dir().join(format!("mahcode-test-ps-{}", SessionId::new()));
    std::fs::create_dir_all(&test_dir).unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let config = DaemonConfig {
        host: "127.0.0.1".to_string(),
        port,
        pid_file: test_dir.join("daemon.pid"),
        db_path: test_dir.join("daemon.db"),
        transcripts_dir: test_dir.join("transcripts"),
        models: Default::default(),
        default_model: None,
        default_model_is_builtin: false,
        max_provider_retries: 10,
        api_token: None,
        allowed_origins: Default::default(),
        browser: Default::default(),
    };
    tokio::spawn(async move {
        let _ = start_server(config, Some(rx), None, None).await;
    });

    for _ in 0..100 {
        if crate::daemon_mgr::check_daemon_health("127.0.0.1", port)
            .await
            .unwrap_or(false)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let base_url = format!("http://127.0.0.1:{port}");
    let custom_dir = test_dir.join("custom_workspace");
    std::fs::create_dir_all(&custom_dir).unwrap();

    let session_a =
        create_session_for_project_dir(&base_url, "Custom Project Session", Some(&custom_dir))
            .await
            .expect("creates session for custom dir");

    let session_b = create_session_for_project_dir(&base_url, "Cwd Session", None)
        .await
        .expect("creates session with fallback cwd");

    let client = reqwest::Client::new();
    let sessions: Vec<SessionRecord> = get_json(&client, &format!("{base_url}/api/sessions"))
        .await
        .unwrap();
    let projects: Vec<ProjectRecord> = get_json(&client, &format!("{base_url}/api/projects"))
        .await
        .unwrap();

    let rec_a = sessions.iter().find(|s| s.id == session_a).unwrap();
    let proj_a = projects.iter().find(|p| p.id == rec_a.project_id).unwrap();
    let canonical_custom = std::fs::canonicalize(&custom_dir).unwrap();
    assert_eq!(
        std::fs::canonicalize(&proj_a.path).unwrap(),
        canonical_custom
    );

    let rec_b = sessions.iter().find(|s| s.id == session_b).unwrap();
    let proj_b = projects.iter().find(|p| p.id == rec_b.project_id).unwrap();
    let canonical_cwd = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
    assert_eq!(std::fs::canonicalize(&proj_b.path).unwrap(), canonical_cwd);

    let missing = Path::new("/remote/nonexistent/workspace/trading");
    let refused = resolve_or_create_project_for_dir(&client, &base_url, missing)
        .await
        .expect_err("a folder that does not exist is not registered");
    assert!(refused.to_string().contains("bad request"), "{refused}");

    // A registered project keeps resolving after its folder is gone.
    let gone = test_dir.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let first = resolve_or_create_project_for_dir(&client, &base_url, &gone)
        .await
        .expect("registers the folder");
    std::fs::remove_dir_all(&gone).unwrap();
    let again = resolve_or_create_project_for_dir(&client, &base_url, Path::new(&first.path))
        .await
        .expect("matches the existing project without its folder");
    assert_eq!(first.id, again.id);

    let _ = tx.send(());
    let _ = std::fs::remove_dir_all(test_dir);
}
