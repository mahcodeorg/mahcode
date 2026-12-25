//! Voice messages: the transcript becomes the text of the person's message.
//!
//! Intake only stores Telegram's file id. Delivery fetches the audio into
//! memory, transcribes it on this computer ([`crate::voice`]) and stores the
//! words in `chat.json` in its place; the audio is never written to disk. A
//! spoken message answers an open question as typed text would, and like typed
//! text never a permission request.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use super::api::{Message, VoiceNote};
use super::chat_store::Inbound;
use super::inbound::{Action, say};
use super::prompts::{Ask, CLOSED_REPLY};
use super::{Role, Shared, TelegramHandle, Timing};
use crate::db::Database;
use crate::voice::{MAX_BYTES, MAX_SECONDS, VoiceError, VoiceState};

/// Tells the model that the words were spoken.
pub(super) const MARKER: &str = "[Voice message, transcribed: words may be misheard]";
/// Characters of a transcript shown back to the person.
const ECHO_CHARS: usize = 1000;
/// Tries across restarts, so a recording that takes the daemon down cannot do
/// so forever.
const MAX_ATTEMPTS: u8 = 2;
/// Telegram shows "typing" for about five seconds.
const TYPING_EVERY: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct VoiceRef {
    pub file_id: String,
    #[serde(default)]
    pub attempts: u8,
    /// The question this message answers.
    #[serde(default)]
    pub answers: Option<String>,
    /// The message text holds the transcript.
    #[serde(default)]
    pub heard: bool,
}

/// The message text for `transcript`, after the caption (or quote) if any.
pub(super) fn compose(content: &str, transcript: &str) -> String {
    let spoken = format!("{MARKER}\n{transcript}");
    match content.trim_end() {
        "" => spoken,
        before => format!("{before}\n\n{spoken}"),
    }
}

pub(super) fn echo(transcript: &str) -> String {
    match transcript.char_indices().nth(ECHO_CHARS) {
        Some((at, _)) => format!(
            "🎤 {}…\n(Shortened here; all of it was passed on.)",
            &transcript[..at]
        ),
        None => format!("🎤 {transcript}"),
    }
}

fn not_ready(role: Role, state: VoiceState) -> &'static str {
    match (state, role) {
        (VoiceState::Missing, _) => {
            "I can't listen to voice messages right now: the speech model file is missing on this computer. Please send text."
        }
        (VoiceState::Downloading, _) => {
            "Voice messages are still being set up. Please try again in a few minutes, or send text."
        }
        (VoiceState::Unsupported, _) => {
            "I can't listen to voice messages on this computer. Please send text."
        }
        (_, Role::System) => {
            "I can't listen to voice messages yet: transcription is not set up. Switch it on in mahcode under Settings, Speech recognition, or send text."
        }
        (_, Role::Personal) => {
            "I can't listen to voice messages yet: that is not set up here. Please ask the owner of this mahcode, or send text."
        }
    }
}

const TOO_LONG: &str = "That's longer than 5 minutes. Please send it in shorter parts.";

fn why(error: VoiceError, role: Role) -> &'static str {
    match error {
        VoiceError::NotSetUp => not_ready(role, VoiceState::Off),
        VoiceError::ModelMissing => not_ready(role, VoiceState::Missing),
        VoiceError::TooLong => TOO_LONG,
        VoiceError::Silent => {
            "I could not hear any words in that voice message, so nothing was sent."
        }
        VoiceError::Unreadable | VoiceError::Failed => {
            "I could not turn that voice message into text, so nothing was sent. Please send it again or type it."
        }
    }
}

impl Shared {
    fn voice_state(&self) -> VoiceState {
        self.voice
            .as_ref()
            .map_or(VoiceState::Off, |v| v.status().state)
    }

    /// Store a voice message for the bot it is meant for.
    pub(super) fn on_voice(
        &mut self,
        db: &Database,
        timing: Timing,
        message: &Message,
        note: &VoiceNote,
    ) -> Vec<Action> {
        let chat_id = message.chat.id;
        let state = self.voice_state();
        if state != VoiceState::Ready {
            return say(chat_id, not_ready(self.role, state));
        }
        if note.duration > MAX_SECONDS || note.file_size.is_some_and(|s| s > MAX_BYTES) {
            return say(chat_id, TOO_LONG);
        }
        let voice = |answers| VoiceRef {
            file_id: note.file_id.clone(),
            attempts: 0,
            answers,
            heard: false,
        };
        let caption = message.caption.as_deref().unwrap_or_default();
        let replied = message.reply_to_message.as_deref().map(|r| r.message_id);
        let request = replied.and_then(|replied| {
            self.chat
                .prompts
                .iter()
                .find(|p| p.chat_id == chat_id && p.message_id == Some(replied))
        });
        if let Some(prompt) = request {
            if matches!(prompt.ask, Ask::Permission { .. } | Ask::Access { .. }) {
                if prompt.open() {
                    return say(
                        chat_id,
                        "Use the buttons to allow or deny. Your voice message was not used.",
                    );
                }
            } else {
                if !prompt.open() {
                    return say(chat_id, CLOSED_REPLY);
                }
                let id = prompt.id.clone();
                let bot = db.get_bot(&prompt.bot_id).ok().flatten();
                let Some(bot) = bot.filter(|bot| self.serves(db, bot)) else {
                    return say(
                        chat_id,
                        "That bot has Telegram switched off, so nothing was sent.",
                    );
                };
                let actions = self.accept(chat_id, &bot, caption.to_string());
                if let Some(held) = self.chat.inbox.last_mut() {
                    held.voice = Some(voice(Some(id)));
                }
                return actions;
            }
        }
        let before = self.chat.inbox.len();
        let actions = self.route(db, timing, message, caption, true);
        if self.chat.inbox.len() > before
            && let Some(held) = self.chat.inbox.last_mut()
        {
            // Like typed text: it answers what the chosen bot is asking.
            let bot_id = held.target.as_ref().filter(|_| replied.is_none());
            let answers = bot_id.and_then(|target| {
                let waiting = self.chat.prompts.iter().rev().find(|p| {
                    p.chat_id == chat_id
                        && p.bot_id == target.bot_id
                        && p.open()
                        && matches!(p.ask, Ask::Question { .. })
                });
                waiting.map(|p| p.id.clone())
            });
            held.voice = Some(voice(answers));
        }
        actions
    }
}

/// Keeps "typing" shown until dropped.
struct Typing(JoinHandle<()>);

impl Drop for Typing {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl TelegramHandle {
    fn typing(&self, chat_id: i64) -> Typing {
        let handle = self.clone();
        Typing(tokio::spawn(async move {
            while let Some(api) = handle.api() {
                let _ = api.send_typing(chat_id).await;
                tokio::time::sleep(TYPING_EVERY).await;
            }
        }))
    }

    /// Change a stored message and save. `None` when it is gone.
    fn update_inbound<T>(
        &self,
        message: &Inbound,
        change: impl FnOnce(&mut Inbound) -> T,
    ) -> Option<T> {
        let mut shared = self.lock();
        let held = shared
            .chat
            .inbox
            .iter_mut()
            .find(|m| m.message_id == message.message_id)?;
        let result = change(held);
        shared.save_chat_logged();
        Some(result)
    }

    async fn give_up(&self, message: &Inbound, text: &str) {
        self.drop_inbound(&[message.message_id]);
        self.say(message.chat_id, text, &[]).await;
    }

    /// Put the transcript into the stored message. Returns it with the words
    /// alone, or `None` when there is nothing to deliver (and, unless the
    /// message was taken away meanwhile, the person has been told).
    pub(super) async fn hear(&self, message: Inbound) -> Option<(Inbound, String)> {
        let file_id = message.voice.as_ref()?.file_id.clone();
        let voice = self.lock().voice.clone()?;
        let _typing = self.typing(message.chat_id);
        let turn = voice.turn().await;
        let api = self.api()?;
        let attempt = self.update_inbound(&message, |held| {
            held.voice.as_mut().map_or(u8::MAX, |v| {
                v.attempts = v.attempts.saturating_add(1);
                v.attempts
            })
        })?;
        let role = self.role();
        if attempt > MAX_ATTEMPTS {
            self.give_up(&message, why(VoiceError::Failed, role)).await;
            return None;
        }
        let audio = match api.download(&file_id, MAX_BYTES).await {
            Ok(audio) => audio,
            Err(error) => {
                tracing::warn!(%error, "telegram: could not download a voice message");
                self.give_up(
                    &message,
                    "I could not download your voice message. Please send it again.",
                )
                .await;
                return None;
            }
        };
        let transcript = match voice.transcribe(&turn, audio).await {
            Ok(heard) => heard.text,
            Err(error) => {
                tracing::warn!(%error, "telegram: a voice message was not transcribed");
                self.give_up(&message, why(error, role)).await;
                return None;
            }
        };
        let updated = self.update_inbound(&message, |held| {
            held.content = compose(&held.content, &transcript);
            if let Some(voice) = &mut held.voice {
                voice.heard = true;
            }
            held.clone()
        })?;
        Some((updated, transcript))
    }
}
