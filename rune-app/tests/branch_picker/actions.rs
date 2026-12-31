//! Switching, a new worktree, late answers and reads.

use mahcode_app::model::actions::GitDone;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::Event;

use super::support::*;

#[test]
fn a_double_press_switches_once() {
    let mut desk = repo();
    switch(&mut desk);
    desk.state.checkout_branch("feature/shed");
    desk.state.new_worktree();
    assert!(desk.commands.try_recv().is_err());
}

#[test]
fn a_switch_updates_the_label_and_closes_the_list() {
    let mut desk = repo();
    let seq = switch(&mut desk);
    done(
        &mut desk.state,
        seq,
        Ok(GitDone::Switched(status("feature/shed"))),
    );
    assert_eq!(current(&desk.state).as_deref(), Some("feature/shed"));
    assert!(desk.state.branches.open.is_none());
    assert!(desk.state.branches.busy.is_none());
}

#[test]
fn the_current_branch_is_not_switched_to() {
    let mut desk = repo();
    desk.state.toggle_branches();
    desk.state.checkout_branch("main");
    assert!(desk.commands.try_recv().is_err());
}

#[test]
fn a_refusal_stays_in_the_list_with_its_words() {
    let mut desk = repo();
    let seq = switch(&mut desk);
    done(
        &mut desk.state,
        seq,
        Err((false, "uncommitted changes".into())),
    );
    assert_eq!(
        desk.state.branches.error.as_deref(),
        Some("uncommitted changes")
    );
    assert!(desk.state.branches.open.is_some());
    assert_eq!(current(&desk.state).as_deref(), Some("main"));
    let seq = {
        desk.state.close_branches();
        new_worktree(&mut desk)
    };
    done(&mut desk.state, seq, Err((true, String::new())));
    assert_eq!(
        desk.state.branches.error.as_deref(),
        Some("Failed to create worktree")
    );
}

#[test]
fn a_new_session_of_a_worktree_is_opened() {
    let mut desk = repo();
    let seq = new_worktree(&mut desk);
    done(&mut desk.state, seq, Ok(worktree("w1", true)));
    assert_eq!(desk.state.chat_id().as_deref(), Some("w1"));
}

#[test]
fn a_worktree_in_the_same_session_stays_and_shows_it() {
    let mut desk = repo();
    let seq = new_worktree(&mut desk);
    done(&mut desk.state, seq, Ok(worktree("s1", false)));
    assert_eq!(desk.state.chat_id().as_deref(), Some("s1"));
    assert_eq!(current(&desk.state).as_deref(), Some("shed-work"));
}

#[test]
fn an_answer_after_another_chat_changes_nothing() {
    let mut desk = repo();
    let seq = new_worktree(&mut desk);
    desk.state.select("b2");
    done(&mut desk.state, seq, Ok(worktree("w1", true)));
    assert_eq!(desk.state.chat_id().as_deref(), Some("s2"));
    assert!(desk.state.overview.store.session("w1").is_none());
    assert!(desk.state.branches.busy.is_none());
}

#[test]
fn an_answer_after_leaving_and_returning_changes_nothing() {
    let mut screen = Screen::new((1200.0, 800.0));
    let seq = reads(&screen.requests, "s1").pop();
    screen.update(|s| {
        let seq = seq.unwrap_or_else(|| {
            s.live(Incoming::Down);
            s.live(Incoming::Up);
            1
        });
        answer(s, "s1", seq, status("main"));
    });
    screen.click("branch");
    screen.click("branch-option-1");
    let seq = match screen.commands.try_recv().unwrap() {
        mahcode_app::model::actions::Command::Checkout { seq, .. } => seq,
        other => panic!("not a checkout: {other:?}"),
    };
    screen.update(|s| s.select("b2"));
    screen.update(|s| s.select("b1"));
    screen.update(|s| done(s, seq, Ok(GitDone::Switched(status("feature/shed")))));
    assert_eq!(current(&screen.rt.state).as_deref(), Some("main"));
}

#[test]
fn a_new_session_never_takes_the_page_from_whoever_opened_another() {
    let mut desk = repo();
    let seq = new_worktree(&mut desk);
    desk.state.open_app_settings(None);
    done(&mut desk.state, seq, Ok(worktree("w1", true)));
    assert_eq!(desk.state.chat_id().as_deref(), Some("s1"));
}

#[test]
fn a_read_asked_before_the_switch_does_not_undo_it() {
    let mut desk = repo();
    desk.requests.try_iter().for_each(drop);
    let seq = switch(&mut desk);
    let read = reads(&desk.requests, "s1")
        .pop()
        .expect("opening the list reads");
    done(
        &mut desk.state,
        seq,
        Ok(GitDone::Switched(status("feature/shed"))),
    );
    answer(&mut desk.state, "s1", read, status("main"));
    assert_eq!(current(&desk.state).as_deref(), Some("feature/shed"));
}

#[test]
fn only_the_newest_read_counts() {
    let mut desk = repo();
    desk.requests.try_iter().for_each(drop);
    desk.state.toggle_branches();
    desk.state.toggle_branches();
    desk.state.toggle_branches();
    let asked = reads(&desk.requests, "s1");
    assert_eq!(asked.len(), 2);
    answer(&mut desk.state, "s1", asked[1], status("feature/shed"));
    answer(&mut desk.state, "s1", asked[0], status("main"));
    assert_eq!(current(&desk.state).as_deref(), Some("feature/shed"));
}

#[test]
fn a_reconnect_reads_the_branches_again() {
    let mut desk = repo();
    desk.requests.try_iter().for_each(drop);
    desk.state.live(Incoming::Down);
    desk.state.live(Incoming::Up);
    assert!(!reads(&desk.requests, "s1").is_empty());
}

#[test]
fn a_session_that_moved_to_another_folder_is_read_again() {
    let mut screen = Screen::new((1200.0, 800.0));
    let in_folder = |dir: &str| {
        let mut own = session("s1", "Gardener");
        own.working_dir = Some(dir.into());
        own
    };
    screen.update(|s| s.overview.store.upsert_session(in_folder("/srv/a")));
    screen.requests.try_iter().for_each(drop);
    screen.update(|s| s.overview.store.upsert_session(in_folder("/srv/b")));
    assert_eq!(reads(&screen.requests, "s1").len(), 1);
}

#[test]
fn a_hand_off_locks_the_picker() {
    let mut desk = repo();
    emit(
        &mut desk.state,
        Event::SessionHandoffStarted {
            session_id: "s1".into(),
            model: "lantern/ember".into(),
            override_current: false,
        },
    );
    desk.state.toggle_branches();
    assert!(desk.state.branches.open.is_none());
}

#[test]
fn a_running_chat_shows_the_list_but_switches_nothing() {
    let mut desk = repo();
    desk.state.bots[0].status = "running".into();
    desk.state.toggle_branches();
    assert!(desk.state.branches.open.is_some());
    desk.state.checkout_branch("feature/shed");
    desk.state.new_worktree();
    assert!(desk.commands.try_recv().is_err());
}

#[test]
fn compaction_and_a_summary_lock_the_picker() {
    for summarizing in [false, true] {
        let mut desk = repo();
        if summarizing {
            desk.state.bots[0].summarizing = true;
        } else {
            desk.state.bots[0].compacting = true;
        }
        desk.state.toggle_branches();
        assert!(desk.state.branches.open.is_none());
    }
}

#[test]
fn an_answer_after_another_tab_changes_nothing() {
    let mut desk = repo();
    let seq = switch(&mut desk);
    desk.state.open_listed("m1");
    done(
        &mut desk.state,
        seq,
        Ok(GitDone::Switched(status("feature/shed"))),
    );
    assert_eq!(desk.state.chat_id().as_deref(), Some("m1"));
    assert_eq!(current(&desk.state).as_deref(), Some("main"));
}
