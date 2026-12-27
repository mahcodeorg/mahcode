use super::*;

fn engine(id: &'static str, status: EngineStatus) -> Engine {
    Engine {
        id,
        status,
        login_command: Some(format!("{id} login")),
    }
}

fn record(statuses: &EngineStatuses, found: &[Engine]) {
    let check = statuses.begin();
    statuses.record(check.ticket, found);
}

fn status_of(view: &View, id: &str) -> EngineStatus {
    view.engines.iter().find(|e| e.id == id).unwrap().status
}

#[test]
fn before_any_check_an_installed_tool_is_unknown() {
    let view = EngineStatuses::default().view(|id| id != "codex");
    assert_eq!(status_of(&view, "claude-code"), EngineStatus::Installed);
    assert_eq!(status_of(&view, "codex"), EngineStatus::NotFound);
}

#[test]
fn a_read_reports_the_last_check_but_never_an_uninstalled_tool() {
    let statuses = EngineStatuses::default();
    record(
        &statuses,
        &[
            engine("claude-code", EngineStatus::SignedOut),
            engine("codex", EngineStatus::Ready),
            engine("antigravity", EngineStatus::NotFound),
        ],
    );
    let view = statuses.view(|_| true);
    assert_eq!(status_of(&view, "claude-code"), EngineStatus::SignedOut);
    assert_eq!(
        view.engines[0].login_command.as_deref(),
        Some("claude-code login")
    );
    // Installed since the check: unknown, not missing.
    assert_eq!(status_of(&view, "antigravity"), EngineStatus::Installed);
    let gone = statuses.view(|_| false);
    assert!(gone.engines.iter().all(|e| e.status == EngineStatus::NotFound));
}

#[test]
fn models_are_listed_again_only_for_tools_that_became_usable() {
    let statuses = EngineStatuses::default();
    let now = [
        engine("claude-code", EngineStatus::Ready),
        engine("codex", EngineStatus::SignedOut),
        engine("antigravity", EngineStatus::Installed),
    ];
    assert!(statuses.changed(&now).is_empty(), "nothing known yet");
    record(
        &statuses,
        &[
            engine("claude-code", EngineStatus::SignedOut),
            engine("codex", EngineStatus::NotFound),
            engine("antigravity", EngineStatus::Ready),
        ],
    );
    assert_eq!(statuses.changed(&now), ["claude-code", "codex"]);
}

#[test]
fn an_older_check_cannot_overwrite_a_newer_one() {
    let statuses = EngineStatuses::default();
    let slow = statuses.begin();
    record(&statuses, &[engine("claude-code", EngineStatus::Ready)]);
    statuses.record(slow.ticket, &[engine("claude-code", EngineStatus::SignedOut)]);
    assert_eq!(
        status_of(&statuses.view(|_| true), "claude-code"),
        EngineStatus::Ready
    );
}

#[test]
fn one_background_check_at_a_time_and_none_while_fresh() {
    let statuses = EngineStatuses::default();
    let first = statuses.begin_if_stale().expect("never checked");
    assert!(statuses.begin_if_stale().is_none(), "one is running");
    assert!(statuses.view(|_| true).checking);
    statuses.record(first.ticket, &[]);
    drop(first);
    assert!(!statuses.view(|_| true).checking);
    assert!(statuses.begin_if_stale().is_none(), "still fresh");
}
