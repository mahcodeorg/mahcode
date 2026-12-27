//! The last known sign-in status of the CLI engines, for the model picker.
//!
//! The statuses come from [`crate::onboarding::engines`]. A read answers at
//! once from the last check and starts a new one in the background when that
//! one is old, so opening the picker never waits for a CLI.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::AppState;
use crate::onboarding::{Engine, EngineStatus};

/// A read older than this starts a new check.
const FRESH_FOR: Duration = Duration::from_secs(30);

const ENGINE_IDS: [&str; 3] = ["claude-code", "codex", "antigravity"];

#[derive(Debug, Serialize)]
pub(crate) struct View {
    pub engines: Vec<Engine>,
    /// A check is running; read again shortly.
    pub checking: bool,
}

#[derive(Default)]
struct Inner {
    known: Vec<(&'static str, EngineStatus, Option<String>)>,
    checked_at: Option<Instant>,
    running: usize,
    /// Checks started, and the newest one recorded: a slow older check must
    /// not overwrite what a later one found.
    started: u64,
    recorded: u64,
}

#[derive(Default)]
pub(crate) struct EngineStatuses(Mutex<Inner>);

pub(crate) static STATUSES: LazyLock<EngineStatuses> = LazyLock::new(EngineStatuses::default);

/// A running check; dropping it (also when cancelled) marks it finished.
pub(crate) struct Check<'a> {
    statuses: &'a EngineStatuses,
    pub(crate) ticket: u64,
}

impl Drop for Check<'_> {
    fn drop(&mut self) {
        self.statuses.lock().running -= 1;
    }
}

impl EngineStatuses {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn begin(&self) -> Check<'_> {
        let mut inner = self.lock();
        inner.started += 1;
        inner.running += 1;
        Check {
            statuses: self,
            ticket: inner.started,
        }
    }

    /// Start a check only when the last one is old and none is running.
    pub(crate) fn begin_if_stale(&self) -> Option<Check<'_>> {
        let mut inner = self.lock();
        if inner.running > 0 || inner.checked_at.is_some_and(|at| at.elapsed() < FRESH_FOR) {
            return None;
        }
        inner.started += 1;
        inner.running += 1;
        Some(Check {
            statuses: self,
            ticket: inner.started,
        })
    }

    /// Engines whose models must be listed again if `found` is recorded: ones
    /// that were signed out or missing at the last check and no longer are.
    pub(crate) fn changed(&self, found: &[Engine]) -> Vec<&'static str> {
        let inner = self.lock();
        found
            .iter()
            .filter(|engine| {
                let before = inner.known.iter().find(|(id, ..)| *id == engine.id);
                match before.map(|(_, status, _)| *status) {
                    Some(EngineStatus::SignedOut) => !matches!(
                        engine.status,
                        EngineStatus::SignedOut | EngineStatus::NotFound
                    ),
                    Some(EngineStatus::NotFound) => engine.status != EngineStatus::NotFound,
                    _ => false,
                }
            })
            .map(|engine| engine.id)
            .collect()
    }

    pub(crate) fn record(&self, ticket: u64, found: &[Engine]) {
        let mut inner = self.lock();
        if ticket < inner.recorded {
            return;
        }
        inner.recorded = ticket;
        inner.checked_at = Some(Instant::now());
        inner.known = found
            .iter()
            .map(|e| (e.id, e.status, e.login_command.clone()))
            .collect();
    }

    /// What to tell a client now. Whether a tool is installed is looked up on
    /// every read; the rest is the last check, `Installed` (unknown) if none.
    pub(crate) fn view(&self, installed: impl Fn(&str) -> bool) -> View {
        let inner = self.lock();
        let engines = ENGINE_IDS
            .into_iter()
            .map(|id| {
                let known = inner.known.iter().find(|(known, ..)| *known == id);
                let (status, login_command) = match known {
                    _ if !installed(id) => (EngineStatus::NotFound, None),
                    Some((_, status, command)) if *status != EngineStatus::NotFound => {
                        (*status, command.clone())
                    }
                    _ => (EngineStatus::Installed, None),
                };
                Engine {
                    id,
                    status,
                    login_command,
                }
            })
            .collect();
        View {
            engines,
            checking: inner.running > 0,
        }
    }
}

pub(crate) fn is_installed(id: &str) -> bool {
    match id {
        "claude-code" => crate::claude_code_discovery::is_claude_code_installed(),
        "codex" => crate::codex_discovery::is_codex_installed(),
        "antigravity" => crate::antigravity_discovery::is_antigravity_installed(),
        _ => false,
    }
}

/// Run the checks, list the models of engines that became usable, and record
/// the result (in that order, so a client that sees it also sees the models).
pub(crate) async fn run_check(state: &AppState, check: Check<'_>) {
    let found = crate::onboarding::engines().await;
    for id in STATUSES.changed(&found) {
        crate::model_cache::refresh_engine_models(&state.discovered_models, id).await;
    }
    STATUSES.record(check.ticket, &found);
}

/// Check in the background if the last result is old.
pub(crate) fn refresh_if_stale(state: &AppState) {
    if let Some(check) = STATUSES.begin_if_stale() {
        let state = state.clone();
        tokio::spawn(async move { run_check(&state, check).await });
    }
}

#[cfg(test)]
#[path = "engine_status_tests.rs"]
mod tests;
