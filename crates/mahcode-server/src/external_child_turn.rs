//! Native `spawn_agent` / `subagent` children on external CLI engines.
//!
//! The agent crate persists the child session and owns its lifecycle; this
//! module runs the one engine turn (the same path a top-level `codex/…`
//! session takes) and hands back the child's final assistant text.

use mahcode_agent::{ExternalChildFuture, ExternalChildTurn};
use mahcode_core::{Role, SessionStatus};

use crate::AppState;
use crate::dispatch_external::detect_external_engine;
use crate::dispatch::load_session_history;

/// Child models served by an external engine (`codex/…`, `claude-code/…`, `antigravity/…`).
pub(crate) fn is_external_child_model(model: &str) -> bool {
    detect_external_engine(Some(model), "", None).is_some()
}

/// Run one external engine turn for an already persisted child session.
pub(crate) fn run_external_child_turn(state: AppState, turn: ExternalChildTurn) -> ExternalChildFuture {
    Box::pin(async move {
        let id = turn.child_session_id;
        let engine = detect_external_engine(Some(&turn.model), "", None)
            .ok_or_else(|| format!("model '{}' is not served by an external engine", turn.model))?;
        let mut record = state
            .db
            .get_session(&id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("child session {id} was not persisted"))?;
        record.permission_mode = Some(
            record
                .permission_mode
                .map_or(turn.permission_mode, |m| m.restrict(turn.permission_mode)),
        );
        let project = state
            .db
            .get_project_by_id(&record.project_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("project {} not found", record.project_id))?;
        let workspace_root = crate::routes_git::resolve_session_workspace(&project, &record);

        let run = crate::dispatch_external::dispatch_external_turn(
            state.clone(),
            id,
            &record,
            &workspace_root,
            &turn.prompt,
            Some(&turn.model),
            engine,
            Default::default(),
        );
        tokio::pin!(run);
        let mut stopping = false;
        loop {
            tokio::select! {
                () = &mut run => break,
                () = tokio::time::sleep(std::time::Duration::from_millis(50)), if !stopping => {
                    if turn.cancel.is_cancelled() {
                        // The child's own token, registered by its turn: the
                        // engine process is killed and the child ends as stopped.
                        let token = state.active_cancellations.read().ok().and_then(|map| map.get(&id).cloned());
                        if let Some(token) = token {
                            token.cancel();
                            stopping = true;
                        }
                    }
                }
            }
        }

        let finished = state.db.get_session(&id).map_err(|e| e.to_string())?;
        let failed = finished
            .as_ref()
            .is_some_and(|r| r.status == SessionStatus::Faulted || r.last_outcome.as_deref() != Some("completed"));
        let last_text = load_session_history(&state.db, &id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .rev()
            .find(|m| m.role == Role::Assistant && !m.content.trim().is_empty())
            .map(|m| m.content);
        match (failed, last_text) {
            (false, Some(text)) => Ok(text),
            (false, None) => Ok(String::new()),
            (true, text) => Err(format!(
                "external engine turn failed for child session {id}{}",
                text.map(|t| format!(": {t}")).unwrap_or_default()
            )),
        }
    })
}

#[cfg(test)]
#[path = "external_child_turn_tests.rs"]
mod tests;
