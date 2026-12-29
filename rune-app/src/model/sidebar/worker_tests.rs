use std::time::{Duration, Instant};

use super::{GAP, MAX_READS, Queue};
use crate::model::sidebar::api::{Data, Want};
use crate::model::sidebar::types::{Project, UiState};

fn projects(ids: &[&str]) -> Result<Data, String> {
    Ok(Data::Projects(
        ids.iter()
            .map(|id| Project {
                id: (*id).into(),
                ..Default::default()
            })
            .collect(),
    ))
}

#[test]
fn workspaces_are_read_as_soon_as_projects_are_known() {
    let mut queue = Queue::default();
    let now = Instant::now();
    queue.all(true);
    while queue.next(now).is_some() {}
    queue.done(Want::Projects, projects(&["a", "b"]), now);
    let waiting: Vec<&Want> = queue.waiting.iter().map(|(w, _)| w).collect();
    assert!(waiting.contains(&&Want::Workspaces("a".into())));
    assert!(waiting.contains(&&Want::Workspaces("b".into())));
}

#[test]
fn reads_are_bounded_and_not_queued_twice() {
    let mut queue = Queue::default();
    let now = Instant::now();
    for i in 0..10 {
        queue.want(Want::Workspaces(i.to_string()), false);
        queue.want(Want::Workspaces(i.to_string()), false);
    }
    assert_eq!(queue.waiting.len(), 10);
    let mut started = 0;
    while queue.next(now).is_some() {
        started += 1;
    }
    assert_eq!(started, MAX_READS);
}

#[test]
fn a_burst_of_events_reads_once_more_after_a_gap() {
    let mut queue = Queue::default();
    let now = Instant::now();
    queue.want(Want::Sessions, true);
    assert!(queue.next(now).is_some());
    for _ in 0..50 {
        queue.want(Want::Sessions, true);
    }
    assert!(queue.next(now).is_none(), "one is under way");
    queue.done(Want::Sessions, Ok(Data::Sessions(Vec::new())), now);
    assert!(queue.next(now).is_none(), "too soon");
    assert!(queue.next(now + GAP).is_some());
    assert!(queue.waiting.is_empty());
}

#[test]
fn an_unchanged_polled_answer_is_not_delivered() {
    let mut queue = Queue::default();
    let now = Instant::now();
    let answer = || Ok(Data::Sessions(Vec::new()));
    assert!(queue.done(Want::Sessions, answer(), now).is_some());
    assert!(queue.done(Want::Sessions, answer(), now).is_none());
    queue.want(Want::Sessions, true);
    queue.next(now + GAP);
    assert!(
        queue.done(Want::Sessions, answer(), now).is_some(),
        "asked for"
    );
}

#[test]
fn shown_external_worktrees_are_asked_for() {
    let mut queue = Queue::default();
    let now = Instant::now();
    queue.done(Want::Projects, projects(&["a"]), now);
    queue.waiting.clear();
    let mut ui = UiState::default();
    ui.prefs.sidebar.show_external_worktrees = true;
    queue.done(Want::UiState, Ok(Data::UiState(Box::new(ui))), now);
    assert_eq!(queue.query, "?include_external=true");
    assert_eq!(queue.waiting.len(), 1);
    assert!(queue.wake(now + Duration::from_secs(60)) <= now + Duration::from_secs(60));
}
