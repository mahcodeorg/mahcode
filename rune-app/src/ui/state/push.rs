//! The app's side of push notifications: tells the [`worker`] which servers are
//! saved and which session is in front, and opens the session of a tapped one.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use super::State;
use crate::model::app_prefs::SettingsSection;
use crate::model::overview::types::Session;
use crate::model::push::controller::Target;
use crate::model::push::worker::{self, Command, Outcome};
use crate::model::push::{PushKind, PushNative, PushView, hex_token, parse_tap};
use crate::model::servers::{Server, Token, TokenVault};

/// How long a tapped session waits for its server (a token may have to be typed).
const PENDING: Duration = Duration::from_secs(5 * 60);

struct PendingOpen {
    server_id: String,
    session_id: String,
    session: Option<Box<Session>>,
    since: Instant,
}

/// What the servers list looked like when the worker last heard it.
#[derive(PartialEq)]
struct Listed {
    generation: u64,
    active: Option<String>,
    servers: Vec<(Server, Option<Token>)>,
}

/// Lives as long as the app: switching the server keeps all of it.
pub struct PushUi {
    tx: Sender<Command>,
    native: Arc<dyn PushNative>,
    pub view: PushView,
    /// A switch or button is waiting for its answer.
    pub busy: bool,
    listed: Option<Listed>,
    pending: Option<PendingOpen>,
    open_session: Option<String>,
    awake: (bool, bool),
}

impl PushUi {
    pub fn is_mac(&self) -> bool {
        self.native.is_mac()
    }

    fn send(&self, command: Command) {
        // The worker ends only with the app.
        let _ = self.tx.send(command);
    }
}

impl State {
    /// Turns notifications on in this app. Returns where taps go.
    pub fn connect_push(
        &mut self,
        native: Arc<dyn PushNative>,
        vault: Arc<dyn TokenVault>,
        path: Option<PathBuf>,
        out: impl Fn(Outcome) + Send + 'static,
    ) -> Sender<Command> {
        let tx = worker::start(Arc::clone(&native), vault, path, out);
        self.push = Some(PushUi {
            tx: tx.clone(),
            native,
            view: PushView::default(),
            busy: false,
            listed: None,
            pending: None,
            open_session: None,
            awake: (false, false),
        });
        tx
    }

    /// The system's answer to the request for a device token.
    pub fn push_token(&mut self, result: Result<Vec<u8>, String>) {
        if let Some(push) = &self.push {
            push.send(Command::Token(result.map(|bytes| hex_token(&bytes))));
        }
    }

    /// The fields of a tapped notification.
    pub fn push_tap(&mut self, fields: &[(String, String)]) {
        if let (Some(push), Some(target)) = (&self.push, parse_tap(fields)) {
            push.send(Command::Tap(target));
        }
    }

    pub fn apply_push(&mut self, outcome: Outcome) {
        let Some(push) = &mut self.push else {
            return;
        };
        match outcome {
            Outcome::View(view) => {
                push.view = *view;
                push.busy = false;
            }
            Outcome::VaultError { server_id, message } => {
                self.server_error = Some((server_id, message));
            }
            Outcome::Tap {
                server_id,
                session_id,
                session,
            } => {
                push.pending = None;
                // Drop whatever is in front.
                self.close_app_settings();
                self.viewer = None;
                self.close_process_log();
                if self.active_server_id.as_deref() != Some(server_id.as_str()) {
                    self.connect_to(&server_id);
                }
                if let Some(push) = &mut self.push {
                    push.pending = Some(PendingOpen {
                        server_id,
                        session_id,
                        session,
                        since: Instant::now(),
                    });
                }
                self.open_pushed();
            }
        }
    }

    /// The person picked a server: an earlier tapped notification gives way.
    pub(in crate::ui) fn drop_pushed(&mut self) {
        if let Some(push) = &mut self.push {
            push.pending = None;
        }
    }

    /// Shows the tapped session once its server's lists are here.
    fn open_pushed(&mut self) -> bool {
        let Some(pending) = self.push.as_ref().and_then(|p| p.pending.as_ref()) else {
            return false;
        };
        if pending.since.elapsed() > PENDING {
            self.drop_pushed();
            return false;
        }
        if self.active_server_id.as_deref() != Some(pending.server_id.as_str())
            || !self.bots_loaded
            || self.onboarding.open
        {
            return false;
        }
        let id = pending.session_id.clone();
        let known = self.bots.iter().any(|b| b.session_id == id)
            || self.overview.store.session(&id).is_some();
        if !known {
            // One made while the app was away; an unknown one is waited for, then dropped.
            let Some(session) = pending.session.as_deref().cloned() else {
                return false;
            };
            self.overview.store.upsert_session(session);
        }
        self.drop_pushed();
        self.open_session(&id);
        true
    }

    /// The session the person is looking at.
    fn session_on_screen(&self) -> Option<String> {
        (self.focused && self.transcript_visible(false) && !self.onboarding.open)
            .then(|| self.chat_id())
            .flatten()
    }

    fn push_targets(&self) -> Vec<Target> {
        self.servers
            .servers
            .iter()
            .map(|server| {
                let active = self.active_server_id.as_deref() == Some(server.id.as_str());
                Target {
                    server: server.clone(),
                    token: self.session_tokens.get(&server.id).cloned(),
                    live: (active && server.is_relay())
                        .then(|| self.connection.as_ref()?.relay_client(&server.base_url))
                        .flatten(),
                }
            })
            .collect()
    }

    fn push_listed(&self) -> Listed {
        Listed {
            generation: self.generation,
            active: self.active_server_id.clone(),
            servers: self
                .servers
                .servers
                .iter()
                .map(|s| (s.clone(), self.session_tokens.get(&s.id).cloned()))
                .collect(),
        }
    }

    /// Keeps the worker and the system up to date. Cheap when nothing changed.
    pub(in crate::ui) fn poll_push(&mut self) -> bool {
        if self.push.is_none() {
            return false;
        }
        let listed = self.push_listed();
        let on_screen = self.session_on_screen();
        let awake = (self.focused, self.online);
        let targets = self
            .push
            .as_ref()
            .filter(|p| p.listed.as_ref() != Some(&listed))
            .map(|_| self.push_targets());
        if let Some(push) = &mut self.push {
            if let Some(targets) = targets {
                push.listed = Some(listed);
                push.send(Command::Servers(targets));
            }
            if push.open_session != on_screen {
                push.native.set_open_session(on_screen.as_deref());
                push.open_session = on_screen;
            }
            let woke = (awake.0 && !push.awake.0) || (awake.1 && !push.awake.1);
            push.awake = awake;
            if woke {
                push.send(Command::Refresh);
                if self.app_settings.open
                    && self.app_settings.section == SettingsSection::Notifications
                {
                    self.push_read_status();
                }
            }
        }
        self.open_pushed()
    }

    /// The Notifications page was opened, or the app came back to it.
    pub(in crate::ui) fn push_read_status(&mut self) {
        let Some(id) = self.active_server_id.clone() else {
            return;
        };
        self.poll_push_servers();
        if let Some(push) = &mut self.push {
            push.view.notice = None;
            push.send(Command::Refresh);
            push.send(Command::Status(id));
        }
    }

    /// Sends the servers list at once, so a command after it finds its server.
    fn poll_push_servers(&mut self) {
        let listed = self.push_listed();
        if self
            .push
            .as_ref()
            .is_some_and(|p| p.listed.as_ref() != Some(&listed))
        {
            let targets = self.push_targets();
            if let Some(push) = &mut self.push {
                push.listed = Some(listed);
                push.send(Command::Servers(targets));
            }
        }
    }

    pub(in crate::ui) fn push_toggle(&mut self, on: bool) {
        let Some(id) = self.active_server_id.clone() else {
            return;
        };
        self.poll_push_servers();
        if let Some(push) = &mut self.push {
            push.busy = true;
            push.view.prefs.entry(id.clone()).or_default().enabled = on;
            push.send(if on {
                Command::Enable(id)
            } else {
                Command::Disable(id)
            });
        }
    }

    pub(in crate::ui) fn push_configure(&mut self, kind: Option<PushKind>, on: bool) {
        let Some(id) = self.active_server_id.clone() else {
            return;
        };
        if let Some(push) = &mut self.push {
            let prefs = push.view.prefs.entry(id.clone()).or_default();
            match kind {
                Some(kind) => {
                    prefs.kinds.retain(|k| *k != kind);
                    if on {
                        prefs.kinds.push(kind);
                    }
                }
                None => prefs.include_title = on,
            }
            let (kinds, include_title) = (prefs.kinds.clone(), prefs.include_title);
            push.send(Command::Configure {
                server_id: id,
                kinds,
                include_title,
            });
        }
    }

    pub(in crate::ui) fn push_test(&mut self) {
        let Some(id) = self.active_server_id.clone() else {
            return;
        };
        if let Some(push) = &mut self.push {
            push.busy = true;
            push.view.notice = None;
            push.send(Command::Test(id));
        }
    }

    /// `old` is being removed, or its token is: the device is deleted there first.
    /// Returns `false` when notifications are not on in this app, so the caller
    /// deletes the token itself.
    pub(in crate::ui) fn push_forget(&mut self, old: &Server, token: Option<Token>) -> bool {
        let active = self.active_server_id.as_deref() == Some(old.id.as_str());
        let live = (active && old.is_relay())
            .then(|| self.connection.as_ref()?.relay_client(&old.base_url))
            .flatten();
        let Some(push) = &mut self.push else {
            return false;
        };
        push.listed = None;
        push.send(Command::Forget {
            target: Box::new(Target {
                server: old.clone(),
                token,
                live,
            }),
            delete_token: true,
        });
        true
    }
}
