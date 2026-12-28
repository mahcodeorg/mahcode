//! Voice messages on both Telegram bots, with a transcriber that is told what
//! to hear.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::{ANNA, BEN, Both};
use crate::db_bots::BotRecord;
use crate::telegram::fake::{FakeTelegram, eventually};
use crate::telegram::tests::{handle_at, timing};
use crate::telegram::tests_chat::permissions::request;
use crate::telegram::tests_chat::prompts::question;
use crate::telegram::tests_chat::{Chat, OWNER};
use crate::telegram::voice_in::MARKER;
use crate::voice::{Settings, Transcript, Turn, Voice, VoiceError, VoiceState, VoiceStatus};

struct Ear {
    state: Mutex<VoiceState>,
    heard: Mutex<VecDeque<Result<&'static str, VoiceError>>>,
    audio: Mutex<Vec<Vec<u8>>>,
    calls: AtomicUsize,
    /// Transcriptions wait while this is shut.
    gate: Arc<Semaphore>,
    slot: Arc<tokio::sync::Mutex<()>>,
}

impl Ear {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(VoiceState::Ready),
            heard: Mutex::default(),
            audio: Mutex::default(),
            calls: AtomicUsize::new(0),
            gate: Arc::new(Semaphore::new(1000)),
            slot: Arc::default(),
        })
    }

    fn will_hear(&self, result: Result<&'static str, VoiceError>) {
        self.heard.lock().unwrap().push_back(result);
    }

    async fn shut(&self) {
        let open = self.gate.available_permits() as u32;
        self.gate.acquire_many(open).await.unwrap().forget();
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    async fn called(&self, times: usize) {
        eventually("transcribing", || self.calls() >= times).await;
    }
}

#[async_trait]
impl Voice for Ear {
    fn status(&self) -> VoiceStatus {
        VoiceStatus {
            state: *self.state.lock().unwrap(),
            settings: Settings::default(),
            size_bytes: 0,
            downloaded_bytes: 0,
            disk_bytes: 0,
            can_download: false,
            error: None,
            found: Vec::new(),
        }
    }

    async fn configure(&self, _settings: Settings) -> Result<(), String> {
        Ok(())
    }

    fn start_download(&self) {
        panic!("a message never starts a download");
    }

    async fn delete(&self) -> std::io::Result<()> {
        Ok(())
    }

    async fn turn(&self) -> Turn {
        Turn::wait(self.slot.clone()).await
    }

    async fn transcribe(&self, _turn: &Turn, audio: Vec<u8>) -> Result<Transcript, VoiceError> {
        self.audio.lock().unwrap().push(audio);
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.gate.acquire().await.unwrap().forget();
        let next = self.heard.lock().unwrap().pop_front();
        next.unwrap_or(Ok("spoken words")).map(|text| Transcript {
            text: text.to_string(),
            duration: std::time::Duration::from_secs(5),
        })
    }
}

/// A voice message with the file `id`.
fn voice(fake: &FakeTelegram, from: i64, id: &str, extra: Value) {
    fake.file_bytes(id, id.as_bytes());
    let mut parts = json!({ "voice": { "file_id": id, "duration": 5 } });
    for (key, value) in extra.as_object().unwrap() {
        parts[key] = value.clone();
    }
    fake.media(from, parts);
}

fn spoken(text: &str) -> String {
    format!("{MARKER}\n{text}")
}

async fn owner() -> (Chat, BotRecord, Arc<Ear>) {
    let chat = Chat::start().await;
    let ear = Ear::new();
    chat.handle.set_voice(ear.clone());
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    (chat, fox, ear)
}

fn position(chat: &Chat, needle: &str) -> usize {
    let replies = chat.replies();
    let found = replies.iter().position(|r| r.contains(needle));
    found.unwrap_or_else(|| panic!("{needle} in {replies:?}"))
}

#[tokio::test]
async fn speech_becomes_the_message_and_is_shown_back_before_the_answer() {
    let (chat, fox, ear) = owner().await;
    ear.will_hear(Ok("/stop feeding the cat"));
    voice(&chat.fake, OWNER, "v1", json!({ "caption": "listen" }));
    chat.reply_containing("reply</b> 0").await;
    chat.quiet().await;
    let expected = format!("listen\n\n{}", spoken("/stop feeding the cat"));
    assert_eq!(chat.heard(&fox), [expected]);
    assert!(position(&chat, "🎤 /stop feeding the cat") < position(&chat, "reply</b> 0"));
    assert_eq!(*ear.audio.lock().unwrap(), [b"v1".to_vec()]);
    assert!(chat.fake.count("sendChatAction") > 0);
    let messages = chat.state.db.list_messages(&fox.session_id).unwrap();
    let via = chat.state.db.get_message_via(messages[0].id).unwrap();
    assert_eq!(via.as_deref(), Some("telegram"));
}

#[tokio::test]
async fn later_messages_wait_for_the_transcript() {
    let (chat, fox, ear) = owner().await;
    ear.shut().await;
    voice(&chat.fake, OWNER, "v1", json!({}));
    ear.called(1).await;
    chat.say("typed afterwards");
    chat.fake.drained().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(chat.heard(&fox).is_empty());
    ear.gate.add_permits(10);
    chat.quiet().await;
    let heard = chat.heard(&fox);
    assert_eq!(heard, [spoken("spoken words"), "typed afterwards".into()]);
}

#[tokio::test]
async fn every_dead_end_is_explained_and_nothing_is_delivered() {
    let (chat, fox, ear) = owner().await;
    chat.fake.media(
        OWNER,
        json!({ "voice": { "file_id": "long", "duration": 301 } }),
    );
    chat.reply_containing("longer than 5 minutes").await;
    assert_eq!(chat.fake.count("getFile"), 0);
    for (result, told) in [
        (Err(VoiceError::Silent), "could not hear any words"),
        (Err(VoiceError::Unreadable), "could not turn that voice message"),
        (Err(VoiceError::TooLong), "Please send it in shorter parts"),
        (Err(VoiceError::ModelMissing), "model file is missing"),
    ] {
        let before = chat.replies().len();
        ear.will_hear(result);
        voice(&chat.fake, OWNER, "v", json!({}));
        eventually(told, || chat.replies()[before..].iter().any(|r| r.contains(told))).await;
    }
    chat.fake.media(
        OWNER,
        json!({ "voice": { "file_id": "gone", "duration": 1 } }),
    );
    chat.reply_containing("could not download your voice message").await;
    for (state, told) in [
        (VoiceState::Off, "Settings, Speech recognition"),
        (VoiceState::Downloading, "still being set up"),
        (VoiceState::Missing, "model file is missing on this computer"),
    ] {
        *ear.state.lock().unwrap() = state;
        let before = chat.replies().len();
        voice(&chat.fake, OWNER, "v", json!({}));
        eventually(told, || chat.replies()[before..].iter().any(|r| r.contains(told))).await;
    }
    chat.quiet().await;
    assert!(chat.heard(&fox).is_empty());
    assert_eq!(chat.calls(), 0);
}

#[tokio::test]
async fn a_restart_while_transcribing_delivers_once() {
    let (mut chat, fox, ear) = owner().await;
    ear.shut().await;
    voice(&chat.fake, OWNER, "v1", json!({}));
    ear.called(1).await;
    chat.fake.drained().await;
    // The daemon dies mid-way: its delivery never finishes.
    chat.handle.stop().await;
    chat.handle.lock().voice = None;
    let again = Ear::new();
    chat.handle = handle_at(chat.dir.path(), &chat.fake.url, timing());
    chat.handle.set_voice(again.clone());
    chat.handle.attach(chat.state.clone());
    chat.handle.start_if_enabled();
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), [spoken("spoken words")]);
    assert_eq!(again.calls(), 1);
}

#[tokio::test]
async fn a_recording_that_keeps_dying_is_given_up_with_a_word() {
    let (mut chat, fox, ear) = owner().await;
    ear.shut().await;
    voice(&chat.fake, OWNER, "v1", json!({}));
    ear.called(1).await;
    chat.fake.drained().await;
    for _ in 0..2 {
        chat.handle.stop().await;
        let next = Ear::new();
        next.shut().await;
        chat.handle = handle_at(chat.dir.path(), &chat.fake.url, timing());
        chat.handle.set_voice(next.clone());
        chat.handle.attach(chat.state.clone());
        chat.handle.start_if_enabled();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    chat.reply_containing("could not turn that voice message").await;
    chat.quiet().await;
    assert!(chat.heard(&fox).is_empty());
}

#[tokio::test]
async fn a_stop_during_transcription_keeps_the_message_unanswered() {
    let (chat, fox, ear) = owner().await;
    ear.shut().await;
    voice(&chat.fake, OWNER, "v1", json!({}));
    ear.called(1).await;
    chat.say("/stop");
    chat.fake.drained().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    ear.gate.add_permits(10);
    chat.reply_containing("The chat was stopped").await;
    chat.quiet().await;
    assert_eq!(chat.heard(&fox).len(), 1, "{:?}", chat.heard(&fox));
    assert!(chat.answers(&fox).is_empty());
}

#[tokio::test]
async fn speech_answers_a_question_like_typed_text() {
    let (chat, fox, ear) = owner().await;
    ear.will_hear(Ok("the green one"));
    ear.will_hear(Ok("no, yellow"));
    chat.asked(&fox, false).await;
    voice(&chat.fake, OWNER, "v1", json!({}));
    chat.reply_containing("🎤 the green one").await;
    eventually("answered", || !chat.answers(&fox).is_empty()).await;
    assert!(chat.answers(&fox)[0].contains("Free-text answer"));
    assert!(chat.answers(&fox)[0].contains(MARKER));
    assert!(chat.answers(&fox)[0].contains("the green one"));
    chat.quiet().await;

    // And as a swipe reply to the question; a late reply says it is closed.
    chat.ask(question("Which size?", false));
    chat.say("again");
    chat.reply_containing("Which size?").await;
    eventually("asked", || chat.id_of("Which size?") > 0).await;
    let id = chat.id_of("Which size?");
    let reply = json!({ "reply_to_message": {
        "message_id": id, "chat": { "id": OWNER, "type": "private" }, "text": "x"
    }});
    voice(&chat.fake, OWNER, "v2", reply.clone());
    eventually("answered again", || {
        chat.answers(&fox).iter().any(|a| a.contains("no, yellow"))
    })
    .await;
    chat.quiet().await;
    voice(&chat.fake, OWNER, "v3", reply);
    chat.reply_containing("no longer open").await;
    assert_eq!(ear.calls(), 2);
}

#[tokio::test]
async fn speech_never_approves_a_permission_request() {
    let (chat, fox, ear) = owner().await;
    chat.switch(&fox, true, true);
    ear.will_hear(Ok("yes, allow it"));
    ear.will_hear(Ok("allow"));
    let waiting = request(&chat, fox.session_id, fox.session_id, "rm x");
    chat.reply_containing("Permission needed").await;
    let id = chat.id_of("Permission needed");
    let reply = json!({ "reply_to_message": {
        "message_id": id, "chat": { "id": OWNER, "type": "private" }, "text": "x"
    }});
    voice(&chat.fake, OWNER, "v1", reply);
    chat.reply_containing("Your voice message was not used").await;
    voice(&chat.fake, OWNER, "v2", json!({}));
    chat.reply_containing("🎤").await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!waiting.decision.is_finished());
    waiting.cancel.store(true, Ordering::SeqCst);
    waiting.decision.abort();
}

#[tokio::test]
async fn a_personal_bot_hears_its_person_and_a_private_one_stays_hidden() {
    let both = Both::start().await;
    let ear = Ear::new();
    both.chat.handle.set_voice(ear.clone());
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    both.chat.state.db.set_bot_private(&nova, true).unwrap();
    ear.will_hear(Ok("a secret wish"));
    voice(&both.pal, ANNA, "v1", json!({}));
    both.told(ANNA, "reply").await;
    assert_eq!(both.chat.heard(&nova), [spoken("a secret wish")]);
    let sent = both.to(ANNA);
    let echo = sent.iter().position(|t| t == "🎤 a secret wish").unwrap();
    assert!(echo < sent.iter().position(|t| t.contains("reply")).unwrap());
    // Only the paired person hears the words.
    assert!(both.to(OWNER).is_empty());
    assert!(!both.chat.replies().iter().any(|r| r.contains("secret wish")));

    ear.will_hear(Err(VoiceError::Silent));
    voice(&both.pal, ANNA, "v2", json!({}));
    both.told(ANNA, "could not hear any words").await;
    *ear.state.lock().unwrap() = VoiceState::Off;
    voice(&both.pal, ANNA, "v3", json!({}));
    both.told(ANNA, "ask the owner of this mahcode").await;
    // A stranger gets nothing and costs nothing.
    *ear.state.lock().unwrap() = VoiceState::Ready;
    voice(&both.pal, BEN, "v4", json!({}));
    both.settle().await;
    assert!(both.to(BEN).is_empty());
    assert_eq!(ear.calls(), 2);
}

#[tokio::test]
async fn unpairing_during_transcription_delivers_nothing() {
    let both = Both::start().await;
    let ear = Ear::new();
    both.chat.handle.set_voice(ear.clone());
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    ear.shut().await;
    voice(&both.pal, ANNA, "v1", json!({}));
    ear.called(1).await;
    both.personal().unpair(&nova.id).unwrap();
    ear.gate.add_permits(10);
    both.settle().await;
    assert!(both.chat.heard(&nova).is_empty());
    assert_eq!(both.to(ANNA).len(), 1, "{:?}", both.to(ANNA));
}
