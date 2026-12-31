//! Actions that wait for the daemon for long. Each runs on its own thread, so the loader keeps
//! reading chats meanwhile.

use std::sync::mpsc::Receiver;

use super::api::Client;
use super::git::{GitStatus, Worktree};
use super::handoff::StreamEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Handoff {
        session_id: String,
        seq: u64,
        model: String,
        override_current: bool,
    },
    Checkout {
        session_id: String,
        seq: u64,
        branch: String,
    },
    Worktree {
        session_id: String,
        seq: u64,
        base_branch: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum GitDone {
    Switched(GitStatus),
    Worktree(Box<Worktree>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Handoff {
        session_id: String,
        seq: u64,
        event: StreamEvent,
    },
    /// A failure says whether it was the worktree's.
    Git {
        session_id: String,
        seq: u64,
        result: Result<GitDone, (bool, String)>,
    },
}

/// Serves commands until the sender is gone.
pub fn run(
    client: Client,
    commands: Receiver<Command>,
    deliver: impl Fn(Outcome) + Send + Clone + 'static,
) {
    for command in commands {
        let (client, deliver) = (client.clone(), deliver.clone());
        std::thread::spawn(move || match command {
            Command::Handoff {
                session_id,
                seq,
                model,
                override_current,
            } => client.handoff_stream(&session_id, &model, override_current, |event| {
                deliver(Outcome::Handoff {
                    session_id: session_id.clone(),
                    seq,
                    event,
                });
            }),
            Command::Checkout {
                session_id,
                seq,
                branch,
            } => {
                let result = client
                    .git_checkout(&session_id, &branch)
                    .map(GitDone::Switched)
                    .map_err(|e| (false, e));
                deliver(Outcome::Git {
                    session_id,
                    seq,
                    result,
                });
            }
            Command::Worktree {
                session_id,
                seq,
                base_branch,
            } => {
                let result = client
                    .git_worktree(&session_id, base_branch.as_deref())
                    .map(|done| GitDone::Worktree(Box::new(done)))
                    .map_err(|e| (true, e));
                deliver(Outcome::Git {
                    session_id,
                    seq,
                    result,
                });
            }
        });
    }
}
