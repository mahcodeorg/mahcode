use serde_json::json;

use super::bot_sessions::{
    MANAGED_SESSIONS_LIMIT, bot_session_rows, can_fold_sessions, is_live_session,
};
use crate::model::overview::types::Session;

fn session(id: &str, status: &str) -> Session {
    Session {
        id: id.to_owned(),
        status: status.to_owned(),
        ..Default::default()
    }
}

#[test]
fn quota_fault_is_not_live_while_normal_fault_and_running_are() {
    let mut quota_fault = session("q", "faulted");
    quota_fault.quota_blocked = Some(json!({"resets_at": "2026-12-30T10:00:00Z"}));
    assert!(!is_live_session(&quota_fault));

    assert!(is_live_session(&session("r", "running")));
    assert!(is_live_session(&session("f", "faulted")));

    let mut attn = session("a", "idle");
    attn.attention = Some(json!("question"));
    assert!(is_live_session(&attn));

    let mut compacting = session("c", "idle");
    compacting.compacting = true;
    assert!(is_live_session(&compacting));

    let mut summarizing = session("s", "idle");
    summarizing.summarizing = true;
    assert!(is_live_session(&summarizing));

    assert!(!is_live_session(&session("i", "idle")));
}

#[test]
fn folded_shows_only_live_and_open_session() {
    let mut quota = session("q", "faulted");
    quota.quota_blocked = Some(json!({"resets_at": "2026-12-30T10:00:00Z"}));
    let items = [
        session("run", "running"),
        session("open", "idle"),
        session("idle", "idle"),
        quota,
    ];
    let refs: Vec<&Session> = items.iter().collect();

    let res = bot_session_rows(&refs, false, false, Some("open"));
    let ids: Vec<&str> = res.rows.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, vec!["run", "open"]);
    assert_eq!(res.hidden_by_limit, 2);
    assert!(res.over_limit);
}

#[test]
fn expanded_fills_to_limit_and_show_all_returns_everything() {
    let items: Vec<Session> = std::iter::once(session("run", "running"))
        .chain((0..7).map(|i| session(&format!("idle-{i}"), "idle")))
        .collect();
    let refs: Vec<&Session> = items.iter().collect();

    let expanded = bot_session_rows(&refs, true, false, None);
    assert_eq!(expanded.rows.len(), MANAGED_SESSIONS_LIMIT);
    assert_eq!(expanded.hidden_by_limit, 3);
    assert!(expanded.over_limit);

    let all = bot_session_rows(&refs, true, true, None);
    assert_eq!(all.rows.len(), items.len());
    assert_eq!(all.hidden_by_limit, 3);
    assert!(all.over_limit);
}

#[test]
fn can_fold_only_when_something_would_be_hidden() {
    let run = session("run", "running");
    let open = session("open", "idle");
    let idle = session("idle", "idle");

    assert!(!can_fold_sessions(&[&run], None));
    assert!(!can_fold_sessions(&[&run, &open], Some("open")));
    assert!(can_fold_sessions(&[&run, &idle], None));
    assert!(can_fold_sessions(&[&open, &idle], Some("open")));
}
