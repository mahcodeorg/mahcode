//! Permission-mode patch handling and response enrichment for
//! `GET /api/sessions/{id}` and `PATCH /api/sessions/{id}`.

use mahcode_core::SystemEvent;
use serde::Deserialize;

use crate::db::SessionRecord;
use crate::db_migrations_permissions::{
    PermissionMode, resolve_effective_permission_mode, supported_permission_modes,
};
use crate::{AppState, ServerError};

/// Deserialize an optional nullable `permission_mode` field in `PATCH /api/sessions/{id}`:
/// - field omitted -> `None` (no change)
/// - `"permission_mode": null` -> `Some(None)` (reset to inherit)
/// - `"permission_mode": "<mode>"` -> `Some(Some(mode))`
pub(crate) fn deserialize_permission_mode_patch<'de, D>(
    deserializer: D,
) -> Result<Option<Option<PermissionMode>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<PermissionMode>::deserialize(deserializer).map(Some)
}

/// Compute `(effective_permission_mode, permission_modes)` for `session`.
pub(crate) fn session_permission_info(
    state: &AppState,
    session: &SessionRecord,
) -> (PermissionMode, Vec<PermissionMode>) {
    let effective = effective_permission_mode_for_session(state, session);
    let modes = supported_permission_modes(session);
    (effective, modes)
}

/// Resolve the effective permission mode for `session` using the current app default.
pub(crate) fn effective_permission_mode_for_session(
    state: &AppState,
    session: &SessionRecord,
) -> PermissionMode {
    // A personal bot's switches are its permissions: nothing prompts.
    if crate::personal::policy_for(&state.db, session.id).is_some() {
        return PermissionMode::FullAccess;
    }
    let default_mode = state
        .db
        .get_default_permission_mode()
        .unwrap_or(PermissionMode::FullAccess);
    resolve_effective_permission_mode(session, default_mode)
}

/// Validate and persist `permission_mode` from `PATCH /api/sessions/{id}`,
/// emitting [`SystemEvent::SessionMetadataChanged`] when the stored value changes.
pub(crate) fn apply_permission_patch(
    state: &AppState,
    session: &mut SessionRecord,
    patch: Option<Option<PermissionMode>>,
) -> Result<(), ServerError> {
    let Some(target) = patch else {
        return Ok(());
    };
    if let Some(mode) = target
        && !supported_permission_modes(session).contains(&mode)
    {
        return Err(ServerError::UnsupportedPermissionMode);
    }
    let changed = session.permission_mode != target;
    state
        .db
        .set_session_permission_mode(&session.id, target)?;
    session.permission_mode = target;
    if changed {
        let _ = state
            .event_bus
            .publish(SystemEvent::SessionMetadataChanged {
                session_id: session.id,
                pinned_at: session.pinned_at,
                archived_at: session.archived_at,
                workspace_id: None,
            });
    }
    Ok(())
}
