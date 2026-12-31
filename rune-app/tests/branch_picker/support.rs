use mahcode_app::model::actions::{Command, GitDone, Outcome};
use mahcode_app::model::git::{GitStatus, Worktree};
use mahcode_app::ui::{Reply, Request, State};

pub use crate::handoff::support::{Desk, Screen, desk, emit, session};

pub fn status(branch: &str) -> GitStatus {
    GitStatus {
        is_git_repo: true,
        current_branch: Some(branch.into()),
        branches: vec!["main".into(), "feature/shed".into()],
        working_dir: "/srv/greenhouse".into(),
        ..GitStatus::default()
    }
}

/// Answers the newest read of `session`'s branches.
pub fn answer(state: &mut State, session: &str, seq: u64, status: GitStatus) {
    state.apply(Reply::Branch {
        session_id: session.into(),
        seq,
        status: Ok(Some(status)),
    });
}

/// The numbers of the reads asked for `session` since the last look.
pub fn reads(requests: &std::sync::mpsc::Receiver<Request>, session: &str) -> Vec<u64> {
    requests
        .try_iter()
        .filter_map(|r| match r {
            Request::Branch { session_id, seq } if session_id == session => Some(seq),
            _ => None,
        })
        .collect()
}

/// The first bot's chat in a git folder on `main`.
pub fn repo() -> Desk {
    let mut desk = desk();
    // Reopening asks again, which gives the number to answer with.
    desk.state.select("b2");
    desk.requests.try_iter().for_each(drop);
    desk.state.select("b1");
    let seq = reads(&desk.requests, "s1").pop().expect("opening asks");
    answer(&mut desk.state, "s1", seq, status("main"));
    desk
}

/// Opens the list and starts a switch; the action's number.
pub fn switch(desk: &mut Desk) -> u64 {
    desk.state.toggle_branches();
    desk.state.checkout_branch("feature/shed");
    match desk.commands.try_recv().expect("the switch is sent") {
        Command::Checkout { seq, branch, .. } => {
            assert_eq!(branch, "feature/shed");
            seq
        }
        other => panic!("not a checkout: {other:?}"),
    }
}

pub fn new_worktree(desk: &mut Desk) -> u64 {
    desk.state.toggle_branches();
    desk.state.new_worktree();
    match desk.commands.try_recv().expect("the worktree is asked") {
        Command::Worktree {
            seq, base_branch, ..
        } => {
            assert_eq!(base_branch.as_deref(), Some("main"));
            seq
        }
        other => panic!("not a worktree: {other:?}"),
    }
}

pub fn done(state: &mut State, seq: u64, result: Result<GitDone, (bool, String)>) {
    state.apply_action(Outcome::Git {
        session_id: "s1".into(),
        seq,
        result,
    });
}

pub fn worktree(id: &str, new: bool) -> GitDone {
    GitDone::Worktree(Box::new(Worktree {
        session: session(id, "In a worktree"),
        git: GitStatus {
            is_worktree: true,
            ..status("shed-work")
        },
        created_new_session: new,
    }))
}

pub fn current(state: &State) -> Option<String> {
    state.chats.get("s1")?.git.as_ref()?.current_branch.clone()
}
