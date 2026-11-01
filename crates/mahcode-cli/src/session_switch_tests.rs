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
