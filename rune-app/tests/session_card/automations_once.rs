use super::*;
use mahcode_app::model::settings::types::{Command as PrefCommand, StampedCommand};
use mahcode_app::model::socket::Incoming;
use std::sync::mpsc;

#[test]
fn missing_automation_asks_at_most_once_per_connection() {
    let mut h = Harness::new("card-auto-once", WIDE);
    let (tx, rx) = mpsc::channel::<StampedCommand>();
    h.rt.update(|s, _| {
        s.preferences.connect(tx);
        s.automations.status = LoadStatus::Ready;
    });

    h.open("other");
    let first: Vec<_> = rx
        .try_iter()
        .filter(|c| {
            matches!(
                c.command,
                PrefCommand::LoadAutomations | PrefCommand::LoadProjects
            )
        })
        .collect();
    assert_eq!(
        first.len(),
        2,
        "first mount for missing automation should ask for automations and projects once"
    );

    // Switch away and back to `other`: must NOT ask again on the same connection.
    h.open("plain");
    let _ = rx.try_iter().count();
    h.open("other");
    let second: Vec<_> = rx
        .try_iter()
        .filter(|c| {
            matches!(
                c.command,
                PrefCommand::LoadAutomations | PrefCommand::LoadProjects
            )
        })
        .collect();
    assert!(
        second.is_empty(),
        "second mount for missing automation on same connection must not ask again (got {})",
        second.len()
    );

    // After a reconnect, a new connection may ask once again.
    h.rt.update(|s, _| {
        s.live(Incoming::Down);
        s.live(Incoming::Up);
    });
    h.open("plain");
    let _ = rx.try_iter().count();
    h.open("other");
    let after_reconnect: Vec<_> = rx
        .try_iter()
        .filter(|c| {
            matches!(
                c.command,
                PrefCommand::LoadAutomations | PrefCommand::LoadProjects
            )
        })
        .collect();
    assert_eq!(
        after_reconnect.len(),
        2,
        "after reconnect, missing automation may be asked once again"
    );
}
