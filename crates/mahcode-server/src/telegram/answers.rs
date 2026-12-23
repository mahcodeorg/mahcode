//! Watches sessions with an unanswered Telegram message: shows "typing", sends
//! the final answer (or a short reason for failure) and says when the app is
//! needed.
//!
//! Only the turn a Telegram message started or steered is answered: tool steps,
//! thinking and turns without such a message are never sent.

use std::collections::{BTreeMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use mahcode_core::{MessageId, Role, SessionId, SessionStatus, SystemEvent};
use tokio::sync::broadcast::error::RecvError;

use super::TelegramHandle;
use super::chat_store::Inbound;
use super::deliver::persisted;
use crate::routes::AppState;

const OPEN_FOR_QUESTION: &str = "I have a question for you. Open mahcode to answer it.";
const OPEN_FOR_PERMISSION: &str =
    "I need a permission to continue. Open mahcode to allow or deny it.";
const STOPPED: &str = "Stopped before an answer was ready.";
const NO_TEXT: &str = "Done, without a written answer. Open mahcode to see what happened.";
const REASON_CHARS: usize = 200;
/// Messages looked at for the answer.
const TAIL: usize = 200;
/// Typing is shown again after this many ticks (Telegram clears it after 5 s).
const TYPING_TICKS: u64 = 4;

/// Steers already in the transcript that run in a later turn (engines that
/// take no input mid-turn). Their turn has not happened yet.
static DEFERRED: LazyLock<Mutex<HashSet<MessageId>>> = LazyLock::new(Mutex::default);

pub(crate) fn defer(id: MessageId) {
    DEFERRED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id);
}

pub(crate) fn resume(ids: &[MessageId]) {
    let mut deferred = DEFERRED.lock().unwrap_or_else(PoisonError::into_inner);
    for id in ids {
        deferred.remove(id);
    }
}

fn deferred(id: MessageId) -> bool {
    DEFERRED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&id)
}

/// One short line, without anything that looks like a secret.
fn plain_reason(error: Option<&str>) -> String {
    let line = error
        .and_then(|e| e.lines().find(|l| !l.trim().is_empty()))
        .unwrap_or_default();
    let words: Vec<&str> = line
        .split_whitespace()
        .map(|word| {
            let secretive =
                word.len() >= 32 && word.chars().any(|c| c.is_ascii_digit()) && !word.contains(' ');
            if secretive { "[…]" } else { word }
        })
        .collect();
    let reason: String = words.join(" ").chars().take(REASON_CHARS).collect();
    if reason.is_empty() {
        "That did not work. Open mahcode to see why.".into()
    } else {
        format!("That did not work: {reason}")
    }
}

impl TelegramHandle {
    /// Unanswered messages that are in a transcript, per session.
    fn awaiting(&self, db: &crate::db::Database) -> BTreeMap<uuid::Uuid, Vec<Inbound>> {
        let inbox = {
            let shared = self.lock();
            if !shared.active() {
                return BTreeMap::new();
            }
            shared.chat.inbox.clone()
        };
        let mut sessions: BTreeMap<uuid::Uuid, Vec<Inbound>> = BTreeMap::new();
        for message in inbox {
            if let Some(target) = &message.target
                && persisted(db, message.message_id)
            {
                sessions
                    .entry(target.session_id.0)
                    .or_default()
                    .push(message);
            }
        }
        sessions
    }

    /// Answer the session's waiting messages if their turn has ended.
    async fn settle(&self, state: &AppState, session_id: SessionId, waiting: &[Inbound]) {
        let waiting: Vec<&Inbound> = waiting.iter().filter(|m| !deferred(m.message_id)).collect();
        let Some(target) = waiting.first().and_then(|m| m.target.clone()) else {
            return;
        };
        let chat_id = waiting[0].chat_id;
        let Ok(Some(session)) = state.db.get_session(&session_id) else {
            let ids: Vec<MessageId> = waiting.iter().map(|m| m.message_id).collect();
            self.drop_inbound(&ids);
            return;
        };
        if session.status == SessionStatus::Running {
            return;
        }
        let outcome = session.last_outcome.as_deref();
        if outcome == Some("input_required") {
            return;
        }
        let free = state.db.turn_lock(session_id).try_lock().is_ok();
        let completed = session.status != SessionStatus::Faulted && outcome == Some("completed");
        let mut ids: Vec<MessageId> = waiting.iter().map(|m| m.message_id).collect();
        let reply = if completed {
            let Ok((history, _)) = state.db.list_messages_page(&session_id, TAIL, None) else {
                return;
            };
            let first = history.iter().position(|m| ids.contains(&m.id));
            let answer = first.and_then(|first| {
                history
                    .iter()
                    .enumerate()
                    .skip(first + 1)
                    .rev()
                    .find(|(_, m)| m.role == Role::Assistant && !m.content.trim().is_empty())
            });
            match answer {
                Some((at, message)) => {
                    // Later messages have not been answered yet.
                    ids.retain(|id| !history.iter().skip(at).any(|m| m.id == *id));
                    message.content.clone()
                }
                None if free => NO_TEXT.to_string(),
                None => return,
            }
        } else if !free {
            return;
        } else if outcome == Some("cancelled") {
            STOPPED.to_string()
        } else {
            let error = state.db.session_last_error(session_id).ok().flatten();
            plain_reason(error.as_deref())
        };
        // Forgotten first: a crash loses an answer rather than repeating it.
        self.drop_inbound(&ids);
        self.notice(&target.bot_id, chat_id, &reply).await;
    }

    /// Say once per message that the app is needed.
    async fn need_app(&self, state: &AppState, session_id: SessionId, text: &str) {
        let Some(waiting) = self.awaiting(&state.db).remove(&session_id.0) else {
            return;
        };
        let first = {
            let mut shared = self.lock();
            let mut fresh = None;
            for message in &mut shared.chat.inbox {
                if waiting.iter().any(|w| w.message_id == message.message_id)
                    && !message.told_to_open
                {
                    message.told_to_open = true;
                    fresh = message.target.clone().map(|t| (t.bot_id, message.chat_id));
                }
            }
            shared.save_chat_logged();
            fresh
        };
        if let Some((bot_id, chat_id)) = first {
            self.notice(&bot_id, chat_id, text).await;
        }
    }

    async fn show_typing(&self, state: &AppState, waiting: &BTreeMap<uuid::Uuid, Vec<Inbound>>) {
        let Some(api) = self.api() else { return };
        let chats: HashSet<i64> = waiting
            .iter()
            .filter(|(session, _)| {
                state
                    .db
                    .get_session(&SessionId(**session))
                    .ok()
                    .flatten()
                    .is_some_and(|s| s.status == SessionStatus::Running)
            })
            .flat_map(|(_, messages)| messages.iter().map(|m| m.chat_id))
            .collect();
        for chat_id in chats {
            let _ = api.send_typing(chat_id).await;
        }
    }
}

/// The daemon's watcher task.
pub(super) async fn watch(handle: TelegramHandle, state: AppState) {
    let mut events = state.event_bus.subscribe();
    let mut permissions = state.permission_service.subscribe();
    let mut tick = tokio::time::interval(handle.timing().tick);
    let mut ticks = 0_u64;
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(SystemEvent::SessionStatusChanged { session_id, status })
                    if status != SessionStatus::Running =>
                {
                    if let Some(waiting) = handle.awaiting(&state.db).remove(&session_id.0) {
                        handle.settle(&state, session_id, &waiting).await;
                    }
                }
                Ok(SystemEvent::QuestionRequested { session_id, .. }) => {
                    handle.need_app(&state, session_id, OPEN_FOR_QUESTION).await;
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            Ok(prompt) = permissions.recv() => {
                handle.need_app(&state, prompt.prompt_session_id, OPEN_FOR_PERMISSION).await;
            }
            _ = tick.tick() => {
                let waiting = handle.awaiting(&state.db);
                // Catches turns whose end event was early or missed.
                for (session, messages) in &waiting {
                    handle.settle(&state, SessionId(*session), messages).await;
                }
                if ticks % TYPING_TICKS == 0 {
                    handle.show_typing(&state, &waiting).await;
                }
                ticks += 1;
            }
        }
    }
}
