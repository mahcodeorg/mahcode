//! Folder access requests on Telegram: who delivers one, its message, and what
//! a press does. The daemon writes the message and reads the press; no model,
//! the delivering bot's included, can answer it.

use std::time::Duration;

use mahcode_core::MessageId;
use serde::Serialize;

use super::chat_store::{Inbound, Target};
use super::format::escape;
use super::prompts::{Ask, Claim, Prompt, header, new_id, visible};
use super::{Role, TelegramHandle};
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::personal::access::requests::{self, Answer, Refused};
use crate::personal::access::store::{Request, Status};
use crate::routes::AppState;

pub(super) const GONE: &str = "No longer needed";
/// Longest path shown; no real folder is longer.
const PATH_CHARS: usize = 3000;
/// How long a delivered answer is waited for before its reply is not followed.
const FOLLOW_POLLS: u32 = 300;

/// A bot the owner can have requests sent through.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SendOption {
    pub bot_id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub kind: BotKind,
}

/// Where a bot's requests go now.
struct Route {
    role: Role,
    via: Option<BotRecord>,
    chats: Vec<i64>,
}

impl TelegramHandle {
    /// The chats in which `bot` can reach someone, on its own Telegram bot.
    fn reach(state: &AppState, bot: &BotRecord) -> Option<(Self, Vec<i64>)> {
        let handle = Self::for_bot(state, bot)?;
        let chats = {
            let shared = handle.lock();
            if !shared.active() || !shared.serves(&state.db, bot) {
                return None;
            }
            shared.recipients(bot)
        };
        (!chats.is_empty()).then_some((handle, chats))
    }

    /// The owner's accounts linked to the system bot.
    fn owner_chats(state: &AppState) -> Vec<i64> {
        let Some(system) = Self::for_state(state) else {
            return Vec::new();
        };
        let shared = system.lock();
        if !shared.active() {
            return Vec::new();
        }
        let links = shared.stored.links.values();
        links
            .filter(|l| l.bot_id.is_none())
            .map(|l| l.chat_id)
            .collect()
    }

    /// Whether the default way to the owner works.
    pub(crate) fn can_tell_owner(state: &AppState) -> bool {
        !Self::owner_chats(state).is_empty()
    }

    /// The bots other than `requester` that can reach someone on Telegram.
    pub(crate) fn access_options(state: &AppState, requester: &str) -> Vec<SendOption> {
        let mut bots = state.db.list_bots(None).unwrap_or_default();
        bots.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        bots.into_iter()
            .filter(|bot| bot.id != requester && Self::reach(state, bot).is_some())
            .map(|bot| SendOption {
                bot_id: bot.id,
                name: bot.name,
                icon: bot.icon,
                color: bot.color,
                kind: bot.kind,
            })
            .collect()
    }

    /// The chosen bot when it works, else the system bot.
    fn route(state: &AppState, requester: &str) -> Option<Route> {
        let via = state.db.access_via(requester).ok().flatten();
        let via = via.filter(|id| id != requester);
        if let Some(bot) = via.and_then(|id| state.db.get_bot(&id).ok().flatten())
            && let Some((handle, chats)) = Self::reach(state, &bot)
        {
            return Some(Route {
                role: handle.role(),
                via: Some(bot),
                chats,
            });
        }
        let chats = Self::owner_chats(state);
        (!chats.is_empty()).then_some(Route {
            role: Role::System,
            via: None,
            chats,
        })
    }

    /// The Telegram chat the running turn of `bot` answers.
    pub(crate) fn asking_chat(state: &AppState, bot: &BotRecord) -> Option<i64> {
        let handle = Self::for_bot(state, bot)?;
        let waiting = handle.awaiting(&state.db).remove(&bot.session_id.0)?;
        waiting.last().map(|m| m.chat_id)
    }

    /// Send the reply to `message_id` to the person who was writing.
    pub(crate) fn follow_access(
        state: &AppState,
        bot_id: &str,
        chat_id: i64,
        message_id: MessageId,
    ) {
        let Ok(Some(bot)) = state.db.get_bot(bot_id) else {
            return;
        };
        let Some(handle) = Self::for_bot(state, &bot) else {
            return;
        };
        let db = state.db.clone();
        tokio::spawn(async move {
            // Only a stored message: anything else would be delivered again.
            for _ in 0..FOLLOW_POLLS {
                if db.message_exists(message_id).unwrap_or(false) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if !db.message_exists(message_id).unwrap_or(false)
                || !handle.allowed(&db, &bot, chat_id)
            {
                return;
            }
            let mut shared = handle.lock();
            shared.chat.inbox.push(Inbound {
                message_id,
                chat_id,
                target: Some(Target {
                    bot_id: bot.id.clone(),
                    session_id: bot.session_id,
                }),
                content: String::new(),
                choice: None,
                files: Vec::new(),
                album: None,
                voice: None,
            });
            shared.save_chat_logged();
        });
    }

    /// Store a message for every waiting request this Telegram bot delivers.
    pub(super) fn note_access(&self, state: &AppState) {
        let role = self.role();
        for request in state.db.pending_access_requests().unwrap_or_default() {
            let Some(route) = Self::route(state, &request.bot_id).filter(|r| r.role == role) else {
                continue;
            };
            let Ok(Some(bot)) = state.db.get_bot(&request.bot_id) else {
                continue;
            };
            let html = request_html(state, &bot, &request);
            for &chat_id in &route.chats {
                let mut shared = self.lock();
                let known = shared.chat.prompts.iter().any(|p| {
                    p.chat_id == chat_id
                        && matches!(&p.ask, Ask::Access { request_id, .. } if *request_id == request.id)
                        && p.outcome.as_deref() != Some(GONE)
                });
                let Some(id) = new_id().filter(|_| !known) else {
                    continue;
                };
                shared.chat.prompts.push(Prompt {
                    id,
                    chat_id,
                    bot_id: bot.id.clone(),
                    session_id: bot.session_id,
                    ask: Ask::Access {
                        request_id: request.id.clone(),
                        write: request.write,
                        via: route.via.as_ref().map(|b| b.id.clone()),
                    },
                    message_id: None,
                    unsendable: false,
                    html: html.clone(),
                    claim: None,
                    outcome: None,
                    edited: false,
                });
                shared.prune_prompts();
                shared.save_chat_logged();
            }
        }
    }

    /// Why the message about `request_id` is over; `None` while it can be
    /// answered here.
    pub(super) fn access_over(
        &self,
        state: &AppState,
        request_id: &str,
        chat_id: i64,
    ) -> Option<&'static str> {
        let Ok(Some(request)) = state.db.access_request(request_id) else {
            return Some(GONE);
        };
        if request.status != Status::Pending {
            return Some(outcome(&request));
        }
        let role = self.role();
        let here = Self::route(state, &request.bot_id)
            .is_some_and(|r| r.role == role && r.chats.contains(&chat_id));
        (!here).then_some(GONE)
    }

    /// Carry out a press; answers what the message shows now.
    pub(super) fn access_answer(
        &self,
        state: &AppState,
        request_id: &str,
        claim: &Claim,
    ) -> &'static str {
        let answer = match claim {
            Claim::Allow => Answer::Allow,
            Claim::ReadOnly => Answer::ReadOnly,
            _ => Answer::Deny,
        };
        match requests::decide(state, request_id, answer) {
            Ok(request) => outcome(&request),
            Err(Refused::NotShareable) => "Not given: the folder changed or can't be shared",
            Err(Refused::Closed(_)) => match state.db.access_request(request_id) {
                Ok(Some(request)) => outcome(&request),
                _ => GONE,
            },
            Err(Refused::Unknown | Refused::Failed) => GONE,
        }
    }
}

fn outcome(request: &Request) -> &'static str {
    match request.status {
        Status::Allowed => "Allowed",
        Status::ReadOnly => "Allowed: read only",
        Status::Denied => "Denied",
        Status::Expired => "Expired",
        Status::Cancelled => "Not given: the folder changed or can't be shared",
        Status::Pending => GONE,
    }
}

/// The message: who asks, the whole folder path, what for, and the bot's own
/// words marked as such. A private bot's words are left out.
fn request_html(state: &AppState, bot: &BotRecord, request: &Request) -> String {
    let settings = state.db.bot_telegram(&bot.id).unwrap_or_default();
    let head = header(settings.emoji_for(bot), &bot.name);
    let path: String = visible(&request.path).chars().take(PATH_CHARS).collect();
    let access = if request.write {
        "Read and change"
    } else {
        "Read only"
    };
    let mut html = format!(
        "{head}📁 <b>Asks to use a folder</b>\n<code>{}</code>\nAccess asked: <b>{access}</b>",
        escape(&path)
    );
    if state.db.is_private_bot(&bot.id).unwrap_or(true) {
        html.push_str("\n\n<i>Its reason is hidden while its chat is private.</i>");
    } else {
        let reason = visible(&request.reason).replace('\n', " ");
        html.push_str(&format!(
            "\n\nThe bot's words:\n<blockquote>{}</blockquote>",
            escape(&reason)
        ));
    }
    html
}
