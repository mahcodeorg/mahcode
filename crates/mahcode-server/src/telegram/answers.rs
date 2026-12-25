//! Watches sessions with an unanswered Telegram message: shows "typing", sends
//! the final answer (or a short reason for failure). Questions and permission
//! requests are handled by [`super::requests`].
//!
//! Only the turn a Telegram message started or steered is answered: tool steps,
//! thinking and turns without such a message are never sent.

use std::collections::{BTreeMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use mahcode_core::{MessageId, Role as MessageRole, SessionId, SessionStatus, SystemEvent};
use tokio::sync::broadcast::error::RecvError;

use super::scheduled::KEEP_SECS;
use super::{Role, TelegramHandle};
use super::chat_store::Inbound;
use super::deliver::persisted;
use crate::db::MessageRecord;
use crate::routes::AppState;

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

/// Where the turn that took `history[first]` ends: at the next message that
/// started a new one (steers arrive before the turn's final answer).
fn turn_end(history: &[MessageRecord], first: usize, ids: &[MessageId]) -> usize {
    history
        .windows(2)
        .enumerate()
        .skip(first)
        .find(|(_, pair)| {
            pair[0].role == MessageRole::Assistant
                && pair[0].tool_calls.is_empty()
                && pair[1].role == MessageRole::User
                && !ids.contains(&pair[1].id)
        })
        .map_or(history.len(), |(at, _)| at + 1)
}

/// When the turn that took `history[first]` began (unix milliseconds): the
/// message after the previous turn's final answer.
fn turn_start(history: &[MessageRecord], first: usize, ids: &[MessageId]) -> i64 {
    let start = history[..=first]
        .windows(2)
        .rposition(|pair| {
            pair[0].role == MessageRole::Assistant
                && pair[0].tool_calls.is_empty()
                && pair[1].role == MessageRole::User
                && (pair[1].id == history[first].id || !ids.contains(&pair[1].id))
        })
        .map_or(0, |at| at + 1);
    history[start].created_at.timestamp_millis()
}

impl TelegramHandle {
    /// Unanswered messages that are in a transcript, per session.
    pub(super) fn awaiting(&self, db: &crate::db::Database) -> BTreeMap<uuid::Uuid, Vec<Inbound>> {
        let inbox = {
            let shared = self.lock();
            if !shared.active() {
                return BTreeMap::new();
            }
            shared.chat.inbox.clone()
        };
        let mut sessions: BTreeMap<uuid::Uuid, Vec<Inbound>> = BTreeMap::new();
        let oldest = chrono::Utc::now().timestamp() - KEEP_SECS;
        for message in inbox {
            if message.scheduled_at.is_some_and(|at| at < oldest)
                && !persisted(db, message.message_id)
            {
                self.drop_inbound(&[message.message_id]);
                continue;
            }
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
        // When the answered turn began, for images its tool calls sent.
        let mut since = None;
        let reply = if completed {
            let Ok((history, _)) = state.db.list_messages_page(&session_id, TAIL, None) else {
                return;
            };
            let first = history.iter().position(|m| ids.contains(&m.id));
            // The owner can type into a personal bot's chat; what a later
            // turn of theirs says is not for the paired person.
            let end = match (first, self.role()) {
                (Some(first), Role::Personal) => turn_end(&history, first, &ids),
                _ => history.len(),
            };
            let answer = first.and_then(|first| {
                history[..end]
                    .iter()
                    .enumerate()
                    .skip(first + 1)
                    .rev()
                    .find(|(_, m)| m.role == MessageRole::Assistant && !m.content.trim().is_empty())
            });
            since = first.map(|first| turn_start(&history, first, &ids));
            match answer {
                Some((at, message)) => {
                    // Later messages have not been answered yet.
                    ids.retain(|id| !history.iter().skip(at).any(|m| m.id == *id));
                    message.content.clone()
                }
                // A scheduled run may have nothing to say.
                None if free && waiting.iter().all(|m| m.scheduled_at.is_some()) => {
                    self.drop_inbound(&ids);
                    return;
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
        match since {
            Some(since) => {
                self.reply(state, &target.bot_id, chat_id, &reply, since)
                    .await;
            }
            None => self.notice(&target.bot_id, chat_id, &reply).await,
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
                    handle.sync_prompts(&state).await;
                    if let Some(waiting) = handle.awaiting(&state.db).remove(&session_id.0) {
                        handle.settle(&state, session_id, &waiting).await;
                    }
                }
                Ok(SystemEvent::QuestionRequested { .. }) => handle.sync_prompts(&state).await,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            Ok(_) = permissions.recv() => handle.sync_prompts(&state).await,
            _ = tick.tick() => {
                if handle.role() == super::Role::Personal {
                    // Its own task: a slow notice must not hold up answers.
                    let (handle, state) = (handle.clone(), state.clone());
                    tokio::spawn(async move {
                        crate::privacy::switch::deliver_due(&state, &handle).await;
                    });
                }
                // Before settling: a request is sent only while its turn is awaited.
                handle.sync_prompts(&state).await;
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

#[cfg(test)]
#[path = "answers_tests.rs"]
mod tests;
