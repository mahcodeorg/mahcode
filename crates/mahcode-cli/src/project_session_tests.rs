use super::*;
use chrono::{Duration, Utc};
use mahcode_core::SessionStatus;

fn session(project: &str, parent: Option<SessionId>, minutes_ago: i64) -> SessionRecord {
    let time = Utc::now() - Duration::minutes(minutes_ago);
    SessionRecord {
        id: SessionId::new(),
        project_id: project.into(),
        parent_session_id: parent,
        agent: "Code".into(),
        title: None,
        status: SessionStatus::Idle,
        selected_model: None,
        opencode_session_id: None,
        created_at: time,
        updated_at: time,
        status_changed_at: None,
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
