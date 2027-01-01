//! The thread the [`Controller`] lives on: one thing at a time, and the timer
//! that tries an unreachable server again.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use super::controller::{Controller, Target};
use super::{PushKind, PushNative, PushTarget, PushView};
use crate::model::overview::types::Session;
use crate::model::servers::TokenVault;

pub enum Command {
    Servers(Vec<Target>),
    /// Back in front or back online: try what failed, and see a changed permission.
    Refresh,
    Enable(String),
    Disable(String),
    Configure {
        server_id: String,
        kinds: Vec<PushKind>,
        include_title: bool,
    },
    Forget {
        target: Box<Target>,
        delete_token: bool,
    },
    Test(String),
    Status(String),
    /// What the system answered to the request for a device token.
    Token(Result<String, String>),
    Tap(PushTarget),
}

pub enum Outcome {
    View(Box<PushView>),
    /// A tapped notification: show this session of that server.
    Tap {
        server_id: String,
        session_id: String,
        session: Option<Box<Session>>,
    },
    VaultError {
        server_id: String,
        message: String,
    },
}

/// Starts the thread. It ends when the last sender is dropped.
pub fn start(
    native: Arc<dyn PushNative>,
    vault: Arc<dyn TokenVault>,
    path: Option<PathBuf>,
    out: impl Fn(Outcome) + Send + 'static,
) -> Sender<Command> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("mahcode-push".into())
        .spawn(move || run(Controller::new(native, vault, path), rx, out));
    tx
}

fn run(mut controller: Controller, rx: Receiver<Command>, out: impl Fn(Outcome)) {
    let mut retry_at: Option<Instant> = None;
    // A tap that started the app waits for the server list.
    let mut early: Option<PushTarget> = None;
    let mut listed = false;
    loop {
        let command = match retry_at {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        let mut tap = None;
        let retry = match command {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => controller.retry(),
            Ok(command) => {
                let mut sync = true;
                match command {
                    Command::Servers(targets) => {
                        controller.set_targets(targets);
                        listed = true;
                        tap = early.take();
                    }
                    Command::Refresh => controller.refresh(),
                    Command::Enable(id) => controller.enable(&id),
                    Command::Disable(id) => controller.disable(&id),
                    Command::Configure {
                        server_id,
                        kinds,
                        include_title,
                    } => controller.configure(&server_id, kinds, include_title),
                    Command::Forget {
                        target,
                        delete_token,
                    } => {
                        if let Err(err) = controller.forget(&target, delete_token) {
                            out(Outcome::VaultError {
                                server_id: target.server.id.clone(),
                                message: format!(
                                    "Couldn't remove the token from the system keychain: {err}"
                                ),
                            });
                        }
                    }
                    Command::Test(id) => {
                        sync = false;
                        controller.test(&id);
                    }
                    Command::Status(id) => {
                        sync = false;
                        controller.read_status(&id);
                    }
                    Command::Token(token) => controller.set_token(token),
                    Command::Tap(target) => {
                        sync = false;
                        if listed {
                            tap = Some(target);
                        } else {
                            early = Some(target);
                        }
                    }
                }
                if sync {
                    // The page shows the choice before the servers have answered.
                    out(Outcome::View(Box::new(controller.view())));
                    let retry = controller.sync();
                    retry_at = retry.map(|wait| Instant::now() + wait);
                }
                None
            }
        };
        if let Some(wait) = retry {
            retry_at = Some(Instant::now() + wait);
        } else if retry_at.is_some_and(|at| at <= Instant::now()) {
            retry_at = None;
        }
        out(Outcome::View(Box::new(controller.view())));
        if let Some(target) = tap
            && let Some((server_id, session)) = controller.resolve(&target)
        {
            out(Outcome::Tap {
                server_id,
                session_id: target.session_id,
                session: session.map(Box::new),
            });
        }
    }
}
