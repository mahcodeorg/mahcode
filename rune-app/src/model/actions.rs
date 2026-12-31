//! Actions that wait for the daemon for long. Each runs on its own thread, so the loader keeps
//! reading chats meanwhile.

use std::sync::mpsc::Receiver;

use super::api::Client;
use super::handoff::StreamEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Handoff {
        session_id: String,
        seq: u64,
        model: String,
        override_current: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Handoff {
        session_id: String,
        seq: u64,
        event: StreamEvent,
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
        });
    }
}
