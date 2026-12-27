//! One-click CLI engine connector: installs a missing CLI (`claude`, `agy`,
//! `codex`), runs its interactive sign-in flow inside a wide pseudo-terminal,
//! captures Claude Code's 1-year `setup-token` from the PTY stream into
//! `secrets/claude-oauth-token`, and refreshes models.
//!
//! The daemon may run without a display (systemd, a headless machine) and the
//! person may be on another device, so the sign-in link the CLI prints is shown
//! in the app and, where the CLI asks for one, a pasted code is passed to it.
//! The CLI's output is never logged or returned: only links to the provider's
//! own hosts and Codex's one-time device code leave this module.

mod flow;
mod install;
mod link;
mod pty;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tokio::sync::mpsc;

use crate::AppState;
use crate::dispatch_external::ExternalEngineKind;
use crate::error::ServerError;
use flow::Host;

/// Lifecycle phase of a one-click engine connection job.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConnectPhase {
    Idle,
    Installing,
    SigningIn,
    Connected,
    Failed,
}

/// What a person needs to finish a sign-in the daemon cannot finish alone.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct SignIn {
    /// An https link to the provider's own sign-in page.
    pub url: String,
    /// One-time code to type on that page (Codex device sign-in).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    /// The CLI waits for the code the page shows to be pasted back.
    pub accepts_code: bool,
    /// The link returns to the daemon's computer, so it only works there.
    pub this_computer_only: bool,
}

/// Public view returned by `POST /api/models/engines/{id}/connect` and
/// `GET /api/models/engines/{id}/connect`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct ConnectView {
    pub engine: &'static str,
    pub phase: ConnectPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
}

struct Job {
    phase: ConnectPhase,
    message: Option<String>,
    sign_in: Option<SignIn>,
    code: Option<mpsc::Sender<String>>,
}

impl Job {
    fn running(&self) -> bool {
        matches!(self.phase, ConnectPhase::Installing | ConnectPhase::SigningIn)
    }

    fn view(&self, engine: &'static str) -> ConnectView {
        ConnectView {
            engine,
            phase: self.phase,
            message: self.message.clone(),
            sign_in: self.sign_in.clone(),
        }
    }
}

/// The connect jobs, at most one running per engine.
#[derive(Default)]
pub(crate) struct Registry(Mutex<HashMap<&'static str, Job>>);

static JOBS: LazyLock<Arc<Registry>> = LazyLock::new(Arc::default);

/// The running job's handle on its entry. Dropped before the job ended (a
/// panic), it marks the job failed so it never stays "signing in".
pub(crate) struct Ticket {
    registry: Arc<Registry>,
    slug: &'static str,
    ended: bool,
}

impl Ticket {
    fn update(&self, change: impl FnOnce(&mut Job)) {
        if let Some(job) = self.registry.lock().get_mut(self.slug) {
            change(job);
        }
    }

    pub(crate) fn progress(&self, phase: ConnectPhase, message: String) {
        self.update(|job| {
            job.phase = phase;
            job.message = Some(message);
            job.sign_in = None;
        });
    }

    /// Publishes what to do next; `sender` receives a pasted code.
    pub(crate) fn sign_in(&self, sign_in: Option<SignIn>, sender: Option<mpsc::Sender<String>>) {
        self.update(|job| {
            job.sign_in = sign_in;
            job.code = sender;
        });
    }

    fn end(&mut self, phase: ConnectPhase, message: Option<String>) {
        self.ended = true;
        self.update(|job| {
            job.phase = phase;
            job.message = message;
            job.sign_in = None;
            job.code = None;
        });
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.ended {
            self.end(
                ConnectPhase::Failed,
                Some("Connect stopped unexpectedly. Try again.".to_string()),
            );
        }
    }
}

impl Registry {
    fn lock(&self) -> MutexGuard<'_, HashMap<&'static str, Job>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn view(&self, slug: &'static str) -> ConnectView {
        self.lock().get(slug).map_or(
            ConnectView {
                engine: slug,
                phase: ConnectPhase::Idle,
                message: None,
                sign_in: None,
            },
            |job| job.view(slug),
        )
    }

    /// Starts a job unless one is running. The ticket is the new job's.
    fn begin(
        self: &Arc<Self>,
        slug: &'static str,
        phase: ConnectPhase,
        message: String,
    ) -> (ConnectView, Option<Ticket>) {
        let mut jobs = self.lock();
        if let Some(job) = jobs.get(slug).filter(|job| job.running()) {
            return (job.view(slug), None);
        }
        let job = Job { phase, message: Some(message), sign_in: None, code: None };
        let view = job.view(slug);
        jobs.insert(slug, job);
        let ticket = Ticket { registry: self.clone(), slug, ended: false };
        (view, Some(ticket))
    }

    /// Hands a pasted sign-in code to the waiting CLI, once.
    fn submit_code(&self, slug: &'static str, raw: &str) -> Result<ConnectView, ServerError> {
        let code = link::clean_code(raw).ok_or_else(|| {
            ServerError::BadRequest("That doesn't look like a sign-in code.".to_string())
        })?;
        let mut jobs = self.lock();
        let waiting = jobs.get_mut(slug).filter(|job| job.running());
        let sent = waiting.and_then(|job| {
            job.code.take()?.try_send(code).ok()?;
            if let Some(sign_in) = &mut job.sign_in {
                sign_in.accepts_code = false;
            }
            job.message = Some("Finishing sign-in…".to_string());
            Some(job.view(slug))
        });
        sent.ok_or_else(|| {
            ServerError::BadRequest("Nothing is waiting for a code. Click Connect again.".to_string())
        })
    }
}

/// Parses a route engine slug (`"claude-code"`, `"codex"`, `"antigravity"`).
pub(crate) fn parse_engine(id: &str) -> Option<(ExternalEngineKind, &'static str)> {
    match id {
        "claude-code" => Some((ExternalEngineKind::ClaudeCode, "claude-code")),
        "codex" => Some((ExternalEngineKind::Codex, "codex")),
        "antigravity" => Some((ExternalEngineKind::Antigravity, "antigravity")),
        _ => None,
    }
}

fn known(id: &str) -> Result<(ExternalEngineKind, &'static str), ServerError> {
    parse_engine(id).ok_or_else(|| ServerError::BadRequest(format!("unknown engine '{id}'")))
}

/// Returns the current connect status for `id`.
pub(crate) fn status(id: &str) -> Result<ConnectView, ServerError> {
    Ok(JOBS.view(known(id)?.1))
}

/// Passes a pasted sign-in code to the running job for `id`.
pub(crate) fn submit_code(id: &str, code: &str) -> Result<ConnectView, ServerError> {
    JOBS.submit_code(known(id)?.1, code)
}

/// Starts (or reports an already running) one-click connect job for `id`.
pub(crate) fn start(state: AppState, id: &str) -> Result<ConnectView, ServerError> {
    let (engine, slug) = known(id)?;
    let host = Host::system(engine);
    let (view, _) = spawn(&JOBS, slug, host, move || async move {
        crate::model_cache::refresh_engine_models(&state.discovered_models, slug).await;
        let check = crate::engine_status::STATUSES.begin();
        crate::engine_status::run_check(&state, check).await;
    });
    Ok(view)
}

/// Starts the job in the background; `connected` runs before it is reported.
fn spawn<F, Fut>(
    registry: &Arc<Registry>,
    slug: &'static str,
    host: Host,
    connected: F,
) -> (ConnectView, Option<tokio::task::JoinHandle<()>>)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let name = host.engine.display_name().to_string();
    let (phase, message) = if (host.find_binary)().is_some() {
        (ConnectPhase::SigningIn, format!("Starting {name} sign-in…"))
    } else {
        (ConnectPhase::Installing, format!("Installing {name} CLI…"))
    };
    let (view, ticket) = registry.begin(slug, phase, message);
    let task = ticket.map(|mut ticket| {
        tokio::spawn(async move {
            // Each step has its own limit; this one catches any that misses it.
            let outcome = tokio::time::timeout(host.timeouts.overall, flow::run(&host, &ticket))
                .await
                .unwrap_or_else(|_| Err(format!("Timed out connecting {name}. Try Connect again.")));
            match outcome {
                Ok(note) => {
                    connected().await;
                    ticket.end(ConnectPhase::Connected, note);
                }
                Err(message) => ticket.end(ConnectPhase::Failed, Some(message)),
            }
        })
    });
    (view, task)
}

#[cfg(test)]
#[path = "engine_connect_tests.rs"]
mod tests;
