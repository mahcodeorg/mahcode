//! Keeps Telegram's buttons in step with what the app shows as waiting.
//!
//! [`TelegramHandle::sync_prompts`] runs on the watcher task: it sends new
//! requests once and ends the ones that are no longer pending (editing the
//! message to say what happened). [`TelegramHandle::respond`] carries out a
//! claim through the same path the app uses, also after a restart.

use std::time::{Duration, Instant};

use mahcode_core::tool::{PermissionCapability, PermissionDecision};
use mahcode_core::{MessageId, SessionId, SystemEvent};

use super::api::{ApiError, TelegramApi};
use super::chat_store::{Inbound, Target};
use super::prompts::{Ask, Claim, Prompt, header, new_id, permission_html, question_html, rows};
use super::{Problem, Role, Shared, TelegramHandle};
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes::AppState;

const NOT_NEEDED: &str = "No longer needed";
const ANSWERED_IN_APP: &str = "Answered in mahcode";
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// How long an answer waits for the asking turn to finish.
const LOCK_WAIT: Duration = Duration::from_secs(10);

/// Something a bot's session is waiting for.
struct Wanted {
    ask: Ask,
    html: String,
}

/// The pending question of the bot's session.
fn pending_question(state: &AppState, session_id: SessionId) -> Option<SystemEvent> {
    let record = state.db.pending_question_call(&session_id).ok()??;
    crate::dispatch::event_from_pending_question(session_id, record).ok()
}

fn wanted(state: &AppState, bot: &BotRecord, head: &str) -> Vec<Wanted> {
    let mut found = Vec::new();
    if let Some(SystemEvent::QuestionRequested {
        message_id,
        call_id,
        question,
        options,
        multi,
        ..
    }) = pending_question(state, bot.session_id)
    {
        found.push(Wanted {
            html: question_html(head, &question, &options, multi),
            ask: Ask::Question {
                message_id,
                call_id,
                selected: vec![false; options.len()],
                labels: options.into_iter().map(|o| o.label).collect(),
                multi,
            },
        });
    }
    // A personal bot's switches decide; it has no permission prompts.
    let requests = match bot.kind {
        BotKind::Project => state.permission_service.pending_for_session(bot.session_id),
        BotKind::Personal => Vec::new(),
    };
    for request in requests {
        // The bot's own session and its direct subagents: what the app shows
        // on the bot.
        let worker = (request.session_id != bot.session_id).then(|| {
            let session = state.db.get_session(&request.session_id).ok().flatten();
            session.map_or_else(
                || "a subagent".to_string(),
                |s| s.title.filter(|t| !t.is_empty()).unwrap_or(s.agent),
            )
        });
        let what = match request.capability {
            PermissionCapability::Shell => "Command",
            PermissionCapability::Automation => "Request",
            PermissionCapability::Read => "Read access to",
            PermissionCapability::Write => "Write access to",
        };
        let target = request.canonical_target.display().to_string();
        let summary = request
            .detail
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(target);
        found.push(Wanted {
            html: permission_html(head, &request.tool_name, worker.as_deref(), what, &summary),
            ask: Ask::Permission {
                request_id: request.request_id,
            },
        });
    }
    found
}

fn still_asking(state: &AppState, session_id: SessionId, request_id: &str) -> bool {
    state
        .permission_service
        .pending_for_session(session_id)
        .iter()
        .any(|p| p.request_id == request_id)
}

/// Why `prompt` is over; `None` while it is still waiting.
fn over(handle: &TelegramHandle, state: &AppState, prompt: &Prompt) -> Option<&'static str> {
    if let Ask::Access { request_id, .. } = &prompt.ask {
        return handle.access_over(state, request_id, prompt.chat_id);
    }
    let bot = state.db.get_bot(&prompt.bot_id).ok().flatten();
    let usable = bot.is_some_and(|bot| {
        bot.session_id == prompt.session_id && handle.allowed(&state.db, &bot, prompt.chat_id)
    });
    if !usable {
        return Some(NOT_NEEDED);
    }
    match &prompt.ask {
        Ask::Question {
            message_id,
            call_id,
            ..
        } => {
            let same = matches!(
                pending_question(state, prompt.session_id),
                Some(SystemEvent::QuestionRequested { message_id: m, call_id: c, .. })
                    if m == *message_id && c == *call_id
            );
            if same {
                return None;
            }
            let answered = state.db.question_answered(*message_id, call_id);
            Some(if answered.unwrap_or(false) {
                ANSWERED_IN_APP
            } else {
                NOT_NEEDED
            })
        }
        Ask::Access { .. } => None,
        Ask::Permission { request_id } => {
            if still_asking(state, prompt.session_id, request_id) {
                return None;
            }
            Some(match state.permission_service.decision_of(request_id) {
                Some(PermissionDecision::Deny) => "Denied in mahcode",
                Some(_) => "Allowed in mahcode",
                None => NOT_NEEDED,
            })
        }
    }
}

/// End the open requests of `chat` (or all) because Telegram is being
/// unlinked or switched off. Best effort: the edits run in the background.
pub(super) fn retire(shared: &mut Shared, chat: Option<i64>) {
    let api = shared.api().ok();
    for prompt in &mut shared.chat.prompts {
        if prompt.outcome.is_some() || chat.is_some_and(|c| c != prompt.chat_id) {
            continue;
        }
        prompt.outcome = Some(NOT_NEEDED.into());
        prompt.claim = None;
        prompt.edited = true;
        let html = std::mem::take(&mut prompt.html);
        if let (Some(api), Some(message_id)) = (api.clone(), prompt.message_id) {
            let chat_id = prompt.chat_id;
            tokio::spawn(async move {
                let html = format!("{html}\n\n<b>{NOT_NEEDED}</b>");
                if let Err(error) = api.edit_text(chat_id, message_id, &html).await {
                    tracing::debug!(%error, "telegram: could not close a request");
                }
            });
        }
    }
}

impl TelegramHandle {
    /// Change one stored request and save.
    fn update_prompt(&self, id: &str, change: impl FnOnce(&mut Prompt)) {
        let mut shared = self.lock();
        if let Some(prompt) = shared.chat.prompts.iter_mut().find(|p| p.id == id) {
            change(prompt);
            shared.save_chat_logged();
        }
    }

    fn may_try(&self, id: &str) -> bool {
        self.lock()
            .retry_at
            .get(id)
            .is_none_or(|at| *at <= Instant::now())
    }

    fn try_later(&self, id: &str) {
        let at = Instant::now() + RETRY_AFTER;
        self.lock().retry_at.insert(id.to_string(), at);
    }

    /// Store a record for every new request that should reach Telegram.
    fn note_new(&self, state: &AppState) {
        let awaited = self.awaiting(&state.db);
        let role = self.role();
        for bot in state.db.list_bots(None).unwrap_or_default() {
            if !role.serves_kind(bot.kind) || !self.serves(&state.db, &bot) {
                continue;
            }
            let Ok(settings) = state.db.bot_telegram(&bot.id) else {
                continue;
            };
            // Always for a turn that came from Telegram, else only if asked.
            let wants = settings.important
                || awaited.contains_key(&bot.session_id.0)
                || self.lock().approving.contains(&bot.session_id.0);
            if !wants {
                continue;
            }
            let head = match role {
                Role::System => header(settings.emoji_for(&bot), &bot.name),
                Role::Personal => String::new(),
            };
            let chats = self.lock().recipients(&bot);
            for request in wanted(state, &bot, &head) {
                for &chat_id in &chats {
                    let mut shared = self.lock();
                    let known = shared
                        .chat
                        .prompts
                        .iter()
                        .any(|p| p.chat_id == chat_id && p.ask.same(&request.ask));
                    let Some(id) = new_id().filter(|_| !known) else {
                        continue;
                    };
                    shared.chat.prompts.push(Prompt {
                        id,
                        chat_id,
                        bot_id: bot.id.clone(),
                        session_id: bot.session_id,
                        ask: request.ask.clone(),
                        message_id: None,
                        unsendable: false,
                        html: request.html.clone(),
                        claim: None,
                        outcome: None,
                        edited: false,
                    });
                    shared.prune_prompts();
                    shared.save_chat_logged();
                }
            }
        }
    }

    /// Send a request's message and save that it was sent. Both happen on a
    /// task of their own: a stop aborts the watcher, which must not lose the
    /// id of a message Telegram has already taken.
    async fn send_prompt(&self, prompt: &Prompt) {
        let order = self.inner.send_order.clone().lock_owned().await;
        let Some(api) = self.api() else { return };
        let task = {
            let mut shared = self.lock();
            let underway = self.inner.sending.clone().try_lock_owned();
            let (false, Ok(underway)) = (shared.stopping, underway) else {
                return;
            };
            let (handle, prompt) = (self.clone(), prompt.clone());
            let task = tokio::spawn(async move {
                let _held = (order, underway);
                handle.deliver_prompt(api, &prompt).await;
            });
            shared.sending_task = Some(task.abort_handle());
            task
        };
        if let Err(error) = task.await {
            tracing::warn!(%error, "telegram: sending a request did not finish");
        }
    }

    async fn deliver_prompt(&self, api: TelegramApi, prompt: &Prompt) {
        let sent = api
            .send_keyboard(prompt.chat_id, &prompt.html, &rows(prompt))
            .await;
        match sent {
            Ok(message_id) => {
                let mut shared = self.lock();
                if let Some(p) = shared.chat.prompts.iter_mut().find(|p| p.id == prompt.id) {
                    p.message_id = Some(message_id);
                }
                let now = chrono::Utc::now().timestamp();
                // A reply to a folder request belongs to the bot delivering
                // it, never to the one asking.
                let from = match &prompt.ask {
                    Ask::Access { via, .. } => via.as_deref(),
                    _ => Some(prompt.bot_id.as_str()),
                };
                if let Some(from) = from {
                    shared.chat.record_sent(prompt.chat_id, message_id, from, now);
                }
                shared.save_chat_logged();
            }
            Err(error) => {
                tracing::warn!(%error, "telegram: could not send a request");
                // Anything else may have been delivered: never send it twice.
                if matches!(
                    error,
                    ApiError::Unreachable | ApiError::Blocked | ApiError::RateLimited(_)
                ) {
                    self.try_later(&prompt.id);
                } else {
                    self.update_prompt(&prompt.id, |p| p.unsendable = true);
                }
                self.note_problem(Problem::from_api(&error, false));
            }
        }
    }

    /// Show the outcome on the message and take its buttons away.
    async fn show_outcome(&self, id: &str) {
        let Some(prompt) = self.prompt(id) else {
            return;
        };
        let (Some(outcome), Some(message_id), false) =
            (&prompt.outcome, prompt.message_id, prompt.edited)
        else {
            return;
        };
        let Some(api) = self.api() else { return };
        let html = format!("{}\n\n<b>{outcome}</b>", prompt.html);
        match api.edit_text(prompt.chat_id, message_id, &html).await {
            Err(error @ (ApiError::Unreachable | ApiError::RateLimited(_))) => {
                tracing::debug!(%error, "telegram: could not close a request yet");
                self.try_later(id);
            }
            result => {
                if let Err(error) = result {
                    tracing::debug!(%error, "telegram: could not close a request");
                }
                self.update_prompt(id, |p| {
                    p.edited = true;
                    p.html.clear();
                });
            }
        }
    }

    async fn close(&self, id: &str, outcome: &str) {
        self.update_prompt(id, |p| {
            p.claim = None;
            p.outcome = Some(outcome.to_string());
        });
        self.show_outcome(id).await;
    }

    pub(super) async fn sync_prompts(&self, state: &AppState) {
        if self.api().is_none() {
            return;
        }
        self.note_new(state);
        self.note_access(state);
        let prompts = self.lock().chat.prompts.clone();
        for prompt in prompts {
            if prompt.outcome.is_some() {
                // A message that was never sent has nothing to edit.
                if !prompt.edited && self.may_try(&prompt.id) {
                    self.show_outcome(&prompt.id).await;
                }
            } else if prompt.claim.is_some() {
                // Being carried out by `respond`.
            } else if let Some(outcome) = over(self, state, &prompt) {
                self.close(&prompt.id, outcome).await;
            } else if prompt.message_id.is_none() && !prompt.unsendable && self.may_try(&prompt.id)
            {
                self.send_prompt(&prompt).await;
            }
        }
    }

    async fn toast(&self, callback_id: Option<&str>, text: &str) {
        if let (Some(id), Some(api)) = (callback_id, self.api())
            && let Err(error) = api.answer_callback(id, text).await
        {
            tracing::debug!(%error, "telegram: could not answer a button press");
        }
    }

    /// Carry out a claim once.
    pub(super) async fn respond(&self, prompt_id: String, callback_id: Option<String>) {
        if !self.lock().responding.insert(prompt_id.clone()) {
            return;
        }
        self.respond_once(&prompt_id, callback_id.as_deref()).await;
        self.lock().responding.remove(&prompt_id);
    }

    async fn respond_once(&self, id: &str, callback_id: Option<&str>) {
        let (Some(state), Some(prompt)) = (self.app(), self.prompt(id)) else {
            return;
        };
        let Some(claim) = prompt.claim.clone() else {
            return;
        };
        if prompt.outcome.is_some() {
            return;
        }
        if let Some(outcome) = over(self, &state, &prompt) {
            self.toast(callback_id, outcome).await;
            self.close(id, outcome).await;
            if callback_id.is_none() {
                self.say(
                    prompt.chat_id,
                    &format!("{outcome}, so your answer was not sent."),
                    &[],
                )
                .await;
            }
            return;
        }
        match (&prompt.ask, claim) {
            (Ask::Access { request_id, .. }, claim) => {
                let outcome = self.access_answer(&state, request_id, &claim);
                self.toast(callback_id, outcome).await;
                self.close(id, outcome).await;
            }
            (Ask::Permission { request_id }, claim) => {
                // Only ever once: never a directory grant or a mode change.
                let (decision, done) = match claim {
                    Claim::Allow => (PermissionDecision::AllowOnce, "Allowed"),
                    _ => (PermissionDecision::Deny, "Denied"),
                };
                let outcome =
                    match state
                        .permission_service
                        .resolve(prompt.session_id, request_id, decision)
                    {
                        Ok(()) => done,
                        Err(_) => NOT_NEEDED,
                    };
                self.toast(callback_id, outcome).await;
                self.close(id, outcome).await;
            }
            (Ask::Question { .. }, Claim::Allow | Claim::ReadOnly | Claim::Deny) => {
                self.close(id, NOT_NEEDED).await
            }
            (
                Ask::Question {
                    message_id,
                    call_id,
                    ..
                },
                Claim::Answer(answer),
            ) => {
                let answered = self
                    .answer_question(&state, &prompt, *message_id, call_id.clone(), answer)
                    .await;
                match answered {
                    Ok(()) => {
                        self.toast(callback_id, "Answered.").await;
                        self.close(id, "Answered").await;
                    }
                    Err(why) => {
                        // Nothing happened; it can be tried again.
                        self.update_prompt(id, |p| p.claim = None);
                        self.toast(callback_id, why).await;
                        if callback_id.is_none() {
                            self.say(prompt.chat_id, why, &[]).await;
                        }
                    }
                }
            }
        }
    }

    /// The app's answer path, with the answer's turn watched so its reply
    /// comes back here.
    async fn answer_question(
        &self,
        state: &AppState,
        prompt: &Prompt,
        message_id: MessageId,
        call_id: String,
        answer: String,
    ) -> Result<(), &'static str> {
        const BUSY: &str = "The bot is busy right now. Try again in a moment.";
        let session_id = prompt.session_id;
        if crate::combine_state::active_combine(&session_id).is_some() {
            return Err("This chat is being combined right now. Try again later.");
        }
        let lock = state.db.turn_lock(session_id);
        let guard = tokio::time::timeout(LOCK_WAIT, lock.lock_owned())
            .await
            .map_err(|_| BUSY)?;
        // The app may have answered while we waited.
        if over(self, state, prompt).is_some() {
            return Err("That question was already answered.");
        }
        self.watch_answer(state, prompt, message_id);
        let state = state.clone();
        tokio::spawn(async move {
            let _guard = guard;
            crate::dispatch::dispatch_answer_question_locked(
                state, session_id, message_id, call_id, answer,
            )
            .await;
        });
        Ok(())
    }

    /// Send back the final answer of the turn this answer continues, also
    /// when the turn did not start in Telegram.
    fn watch_answer(&self, state: &AppState, prompt: &Prompt, asked_by: MessageId) {
        let awaited = self.awaiting(&state.db);
        if awaited.contains_key(&prompt.session_id.0) {
            return;
        }
        let mut shared = self.lock();
        shared.chat.inbox.push(Inbound {
            message_id: asked_by,
            chat_id: prompt.chat_id,
            target: Some(Target {
                bot_id: prompt.bot_id.clone(),
                session_id: prompt.session_id,
            }),
            content: String::new(),
            choice: None,
            files: Vec::new(),
            album: None,
            voice: None,
        });
        shared.save_chat_logged();
    }
}
