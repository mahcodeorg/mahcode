//! `/stop`: the app's Stop for the bot the owner is talking to.

use mahcode_core::SessionStatus;

use super::TelegramHandle;
use crate::routes::AppState;

/// Whether the app would show something to stop.
fn busy(state: &AppState, session_id: mahcode_core::SessionId) -> bool {
    let tree = state.db.list_session_tree(&session_id).unwrap_or_default();
    tree.iter().any(|session| {
        session.status == SessionStatus::Running
            || state.db.turn_lock(session.id).try_lock().is_err()
            || state
                .active_cancellations
                .read()
                .expect("cancellation lock poisoned")
                .contains_key(&session.id)
    })
}

impl TelegramHandle {
    pub(super) async fn stop_bot(&self, chat_id: i64, bot_id: &str) {
        let Some(state) = self.app() else { return };
        let Ok(Some(bot)) = state.db.get_bot(bot_id) else {
            return;
        };
        if !self.allowed(&state.db, &bot, chat_id) {
            return;
        }
        // A stop of an idle session would still silence its automatic work.
        // A message still on its way (a download) is stopped too.
        let on_the_way = {
            let shared = self.lock();
            shared.chat.inbox.iter().any(|m| {
                shared.in_flight.contains(&m.message_id)
                    && m.target
                        .as_ref()
                        .is_some_and(|t| t.session_id == bot.session_id)
            })
        };
        let reply = if !on_the_way && !busy(&state, bot.session_id) {
            if matches!(state.db.pending_question_call(&bot.session_id), Ok(Some(_))) {
                "Nothing is running: I am waiting for your answer to a question.".to_string()
            } else {
                "Nothing is running, so there was nothing to stop.".to_string()
            }
        } else {
            match crate::session_stop::stop_session(&state, bot.session_id).await {
                Ok(outcome) => {
                    let subagents = outcome
                        .sessions
                        .iter()
                        .filter(|s| s.session_id != bot.session_id && s.was_running)
                        .count();
                    match subagents {
                        0 => "Stopped my running turn.".to_string(),
                        1 => "Stopped my running turn and 1 subagent.".to_string(),
                        n => format!("Stopped my running turn and {n} subagents."),
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "telegram: could not stop a session");
                    "I could not stop. Open mahcode to stop me.".to_string()
                }
            }
        };
        self.notice(bot_id, chat_id, &reply).await;
    }
}
