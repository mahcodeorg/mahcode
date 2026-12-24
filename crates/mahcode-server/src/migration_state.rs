//! Live cross-engine migration state and RAII lifecycle guard.
//!
//! Tracks sessions currently executing a cross-engine migration in
//! [`AppState::active_migrations`] so:
//! - WebSocket clients receive [`SystemEvent::SessionMigrationStarted`] and
//!   [`SystemEvent::SessionMigrationFinished`].
//! - Reconnecting clients querying `GET /api/sessions/{id}` or
//!   `GET /api/v1/sessions/{id}` observe the active migration in `migration`.
//! - Every exit path (success, failure, cancellation, panic) clears the state
//!   and emits `SessionMigrationFinished` via [`MigrationGuard`]'s `Drop`.

use mahcode_core::summary_progress::SummaryProgressSnapshot;
use mahcode_core::{MigrationStrategy, SessionId, SystemEvent};
use serde::{Deserialize, Serialize};

use crate::AppState;

/// Descriptive payload for an in-progress cross-engine migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveMigration {
    pub from: String,
    pub from_key: String,
    pub to: String,
    pub to_key: String,
    pub model: Option<String>,
    pub strategy: String,
    pub summary_model: Option<String>,
    pub headline: String,
}

/// Response wrapper for `GET /api/sessions/{id}` that flattens
/// [`crate::SessionRecord`] and attaches any live [`ActiveMigration`]
/// plus resolved permission info.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionWithMigration {
    #[serde(flatten)]
    pub session: crate::SessionRecord,
    pub migration: Option<ActiveMigration>,
    /// Live handoff, when this session is currently handing its context over.
    pub handoff: Option<crate::handoff_state::ActiveHandoff>,
    /// Live combine job lock, when this session is part of an active/paused combine.
    pub combining: Option<crate::combine_state::ActiveCombine>,
    /// True while a compaction is actively running for this session.
    pub compacting: bool,
    /// Start time and stage of the running progress card, if there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary_progress: Option<SummaryProgressSnapshot>,
    pub effective_permission_mode: crate::db_migrations_permissions::PermissionMode,
    pub permission_modes: Vec<crate::db_migrations_permissions::PermissionMode>,
}

/// One entry of `GET /api/sessions`: the record plus the live background
/// activity (`summarizing`, `migrating` or `handoff`) so a freshly loaded
/// list can mark running sessions.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionListEntry {
    #[serde(flatten)]
    pub session: crate::SessionRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<&'static str>,
    #[serde(flatten)]
    pub stats: crate::SessionMessageStats,
}

impl SessionListEntry {
    pub(crate) fn for_session(
        state: &AppState,
        session: crate::SessionRecord,
        stats: crate::SessionMessageStats,
    ) -> Self {
        let activity = if let Some(migration) = active_migration(state, &session.id) {
            Some(if migration.strategy == "summarize" {
                "summarizing"
            } else {
                "migrating"
            })
        } else if crate::bot_compactor::is_compacting(&session.id) {
            Some("compacting")
        } else if crate::handoff_state::active_handoff(&session.id).is_some() {
            Some("handoff")
        } else if crate::combine_state::active_combine(&session.id).is_some() {
            Some("combining")
        } else {
            None
        };
        Self {
            session,
            activity,
            stats,
        }
    }
}

impl SessionWithMigration {
    pub(crate) fn for_session(state: &AppState, session: crate::SessionRecord) -> Self {
        let migration = active_migration(state, &session.id);
        let handoff = crate::handoff_state::active_handoff(&session.id);
        let combining = crate::combine_state::active_combine(&session.id);
        let summary_progress = state.event_bus.summary_progress(&session.id);
        // The registry knows bot and `/compact` runs; the bus also knows automatic ones.
        let compacting = crate::bot_compactor::is_compacting(&session.id)
            || summary_progress
                .as_ref()
                .is_some_and(|p| p.compaction_ms.is_some());
        let (effective_permission_mode, permission_modes) =
            crate::routes_permissions::session_permission_info(state, &session);
        Self {
            session,
            migration,
            handoff,
            combining,
            compacting,
            summary_progress,
            effective_permission_mode,
            permission_modes,
        }
    }
}

/// Render the human-facing headline for a migration strategy.
pub(crate) fn migration_headline(
    strategy: MigrationStrategy,
    summary_model: Option<&str>,
    from_name: &str,
    to_name: &str,
) -> String {
    match strategy {
        MigrationStrategy::Summarize => match summary_model {
            Some(m) => format!("Summarizing with {m} and migrating to {to_name} from {from_name}"),
            None => format!("Summarizing and migrating to {to_name} from {from_name}"),
        },
        MigrationStrategy::Fresh => {
            format!("Migrating to {to_name} from {from_name} (fresh start)")
        }
        MigrationStrategy::AsIs => format!("Migrating to {to_name} from {from_name}"),
    }
}

/// Read the active migration snapshot for `session_id`, if one is in flight.
pub(crate) fn active_migration(state: &AppState, session_id: &SessionId) -> Option<ActiveMigration> {
    state
        .active_migrations
        .read()
        .ok()
        .and_then(|map| map.get(session_id).cloned())
}

/// RAII guard for a single session's in-flight migration.
///
/// Dropping the guard without calling [`MigrationGuard::finish`] (e.g. on
/// cancellation, early error return, or task panic) still clears
/// `active_migrations` and publishes `SessionMigrationFinished`.
pub(crate) struct MigrationGuard {
    state: AppState,
    session_id: SessionId,
    headline: String,
    finished: bool,
}

impl MigrationGuard {
    /// Record `info` in `state.active_migrations` and publish
    /// [`SystemEvent::SessionMigrationStarted`].
    pub(crate) fn start(state: AppState, session_id: SessionId, info: ActiveMigration) -> Self {
        let headline = info.headline.clone();
        if let Ok(mut map) = state.active_migrations.write() {
            map.insert(session_id, info.clone());
        }
        let _ = state.event_bus.publish(SystemEvent::SessionMigrationStarted {
            session_id,
            from: info.from,
            from_key: info.from_key,
            to: info.to,
            to_key: info.to_key,
            model: info.model,
            strategy: info.strategy,
            summary_model: info.summary_model,
            headline: info.headline,
        });
        Self {
            state,
            session_id,
            headline,
            finished: false,
        }
    }

    /// Mark the migration complete and publish
    /// [`SystemEvent::SessionMigrationFinished`] with the final counts/method.
    pub(crate) fn finish(mut self, carried: usize, omitted: usize, method: &str) {
        self.finished = true;
        finish_migration(
            &self.state,
            self.session_id,
            &self.headline,
            carried,
            omitted,
            method,
        );
    }
}

impl Drop for MigrationGuard {
    fn drop(&mut self) {
        if !self.finished {
            finish_migration(
                &self.state,
                self.session_id,
                &self.headline,
                0,
                0,
                "direct",
            );
        }
    }
}

fn finish_migration(
    state: &AppState,
    session_id: SessionId,
    headline: &str,
    carried: usize,
    omitted: usize,
    method: &str,
) {
    if let Ok(mut map) = state.active_migrations.write() {
        map.remove(&session_id);
    }
    let _ = state.event_bus.publish(SystemEvent::SessionMigrationFinished {
        session_id,
        headline: headline.to_string(),
        carried,
        omitted,
        method: method.to_string(),
    });
}

#[cfg(test)]
#[path = "migration_state_tests.rs"]
mod migration_state_tests;
