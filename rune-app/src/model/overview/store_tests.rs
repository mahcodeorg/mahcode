use super::api::{Data, McpMode, Want, parse};
use super::store::Store;

fn sessions(body: &str) -> Data {
    parse(&Want::Sessions, body).unwrap()
}

const LIST: &str = r#"[
  {"id": "old", "owner_session_id": "s1", "status": "completed", "updated_at": "2026-03-01T10:00:00Z"},
  {"id": "new", "owner_session_id": "s1", "status": "completed", "updated_at": "2026-03-03T10:00:00Z"},
  {"id": "run", "owner_session_id": "s1", "status": "running", "updated_at": "2026-03-02T10:00:00Z"},
  {"id": "gone", "owner_session_id": "s1", "status": "idle", "archived_at": "2026-03-02T10:00:00Z"},
  {"id": "other", "owner_session_id": "s2", "status": "running", "title": null, "agent": null}
]"#;

#[test]
fn managed_sessions_are_the_owners_with_running_first() {
    let mut store = Store::default();
    store.apply(&Want::Sessions, Ok(sessions(LIST)));
    let ids: Vec<_> = store.managed("s1").iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["run", "new", "old"]);
    assert_eq!(store.session("other").unwrap().label(), "Untitled session");
    store.remove_session("new");
    assert!(store.session("new").is_none());
}

#[test]
fn a_failed_read_keeps_what_was_there() {
    let mut store = Store::default();
    store.loading(&Want::Sessions);
    assert!(store.sessions().loading);
    store.apply(&Want::Sessions, Ok(sessions(LIST)));
    store.apply(&Want::Sessions, Err("no answer".into()));
    let section = store.sessions();
    assert_eq!(section.data.map(<[_]>::len), Some(5));
    assert_eq!(section.error, Some("no answer"));
    assert!(!section.loading);
    assert!(store.models().data.is_none(), "one failure stays its own");
}

#[test]
fn every_way_of_asking_for_mcp_shares_one_answer() {
    let mut store = Store::default();
    let want = Want::Mcp {
        session: "s1".into(),
        mode: McpMode::Refresh,
    };
    let data = parse(&want, r#"[{"name": "files", "status": "idle"}]"#).unwrap();
    store.apply(&want, Ok(data));
    assert_eq!(store.mcp("s1").data.map(<[_]>::len), Some(1));
}
