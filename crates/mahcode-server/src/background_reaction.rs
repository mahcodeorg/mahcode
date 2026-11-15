use crate::routes::AppState;
use mahcode_core::{SessionId, SessionStatus};

/// Resume an idle parent for persisted child reports without creating a user message.
pub(crate) async fn dispatch_background_reaction(state: AppState, session_id: SessionId) {
    if state.db.has_stop_latch(&session_id).unwrap_or(true) {
        return;
    }
    let lock = state.db.turn_lock(session_id);
    let Ok(_guard) = lock.try_lock() else { return };
    // A stop may have landed between the latch check and the lock.
    if state.db.has_stop_latch(&session_id).unwrap_or(true) {
        return;
    }
    match state.db.pending_question_call(&session_id) {
        Ok(None) => {}
        Ok(Some(_)) => return,
        Err(error) => {
            tracing::warn!(%error, "failed to check pending parent question");
            return;
        }
    }
    let Ok(Some(session)) = state.db.get_session(&session_id) else {
        return;
    };
    if session.status == SessionStatus::Running {
        return;
    }
    if session.status == SessionStatus::Faulted
        && !state
            .db
            .reaction_was_interrupted(&session_id)
            .unwrap_or(false)
    {
        return;
    }
    if !state
        .db
        .parents_needing_reaction()
        .is_ok_and(|parents| parents.contains(&session_id))
    {
        return;
    }
    if let Err(error) = state.db.mark_reaction_started(&session_id, true) {
        tracing::warn!(%error, "failed to persist background reaction start");
        return;
    }
    crate::dispatch::dispatch_turn_locked(
        state.clone(),
        session_id,
        Vec::new(),
        session.selected_model,
        None,
        None,
    )
    .await;
    if let Err(error) = state.db.mark_reaction_started(&session_id, false) {
        tracing::warn!(%error, "failed to clear background reaction start");
    }
}
