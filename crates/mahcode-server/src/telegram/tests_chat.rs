//! The linked owner's chat with Project Bots, against [`super::fake`] and a
//! scripted model.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_core::{Role, Session, SessionStatus, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Semaphore;

use super::bot_settings::BotTelegram;
use super::fake::{FakeTelegram, TOKEN, error, eventually};
use super::outbound::SendError;
use super::tests::{code, handle_at, status, timing, wait_state};
use super::{TelegramHandle, Timing};
use crate::db::{Database, ProjectRecord};
use crate::db_bots::BotRecord;
use crate::{AppState, TranscriptManager};

#[path = "tests_files_in.rs"]
mod files_in;
#[path = "tests_files_out.rs"]
mod files_out;
#[path = "tests_permissions.rs"]
pub(super) mod permissions;
#[path = "tests_personal.rs"]
mod personal;
#[path = "tests_prompts.rs"]
pub(super) mod prompts;
#[path = "tests_stop.rs"]
mod stop;
#[path = "tests_chat_tools.rs"]
mod tools;

pub(super) const OWNER: i64 = 7;

/// Answers `reply N` (or the set text); calls wait while the gate is shut.
pub(super) struct Model {
    calls: AtomicUsize,
    gate: Arc<Semaphore>,
    gated: std::sync::atomic::AtomicBool,
    /// Tool calls to make, one per request, before answering with text.
    pub tools: Mutex<VecDeque<(&'static str, Value)>>,
    /// Texts to answer with, before the numbered ones.
    pub answers: Mutex<VecDeque<String>>,
    /// Names of the tools offered in the latest request.
    pub offered: Mutex<Vec<String>>,
}

#[async_trait]
impl LlmProvider for Model {
    fn provider_name(&self) -> &'static str {
        "telegram-test"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        *self.offered.lock().unwrap() = request.tools.iter().map(|t| t.name.clone()).collect();
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.gated.load(Ordering::SeqCst) {
            self.gate.acquire().await.unwrap().forget();
        }
        let call = self.tools.lock().unwrap().pop_front();
        let chunk = match call {
            Some((name, arguments)) => StreamChunk::ToolCall(ToolCallDelta {
                index: 0,
                id: Some(format!("call-{index}")),
                name: Some(name.to_string()),
                arguments_delta: arguments.to_string(),
            }),
            None => StreamChunk::Content(
                self.answers
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_else(|| format!("**reply** {index}")),
            ),
        };
        let chunks = [chunk, StreamChunk::Done(None)];
        Ok(Box::pin(stream::iter(chunks.map(Ok))))
    }
}

pub(super) struct Chat {
    pub fake: FakeTelegram,
    pub dir: TempDir,
    pub handle: TelegramHandle,
    pub state: AppState,
    pub model: Arc<Model>,
}

fn app_state(dir: &TempDir, model: Arc<Model>) -> AppState {
    let db = Arc::new(Database::open_in_memory().unwrap());
    // The test directory is the data directory; the project is beside it.
    let project = dir.path().join("proj");
    std::fs::create_dir_all(&project).unwrap();
    db.insert_project(&ProjectRecord {
        id: "p".into(),
        path: project.to_string_lossy().into_owned(),
        name: "proj".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(model),
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

impl Chat {
    /// Connected, linked to [`OWNER`] and serving a daemon without bots.
    pub async fn start_with(timing: Timing) -> Self {
        let fake = FakeTelegram::start().await;
        let dir = TempDir::new().unwrap();
        let model = Arc::new(Model {
            calls: AtomicUsize::new(0),
            gate: Arc::new(Semaphore::new(0)),
            gated: Default::default(),
            tools: Default::default(),
            answers: Default::default(),
            offered: Default::default(),
        });
        let state = app_state(&dir, model.clone());
        let handle = handle_at(dir.path(), &fake.url, timing);
        handle.attach(state.clone());
        handle.connect(TOKEN).await.unwrap();
        wait_state(&handle, "connected").await;
        fake.message(OWNER, "private", &format!("/start {}", code(&handle)));
        wait_state(&handle, "linked").await;
        fake.drained().await;
        let chat = Self {
            fake,
            dir,
            handle,
            state,
            model,
        };
        eventually("the linking answer", || !chat.fake.sent().is_empty()).await;
        chat
    }

    pub async fn start() -> Self {
        Self::start_with(timing()).await
    }

    /// A bot with Telegram switched on.
    pub fn bot(&self, name: &str) -> BotRecord {
        let session = self
            .state
            .db
            .insert_session(&Session::new("Code", "p", None))
            .unwrap();
        let bot = BotRecord {
            id: format!("bot-{name}"),
            project_id: "p".into(),
            session_id: session,
            name: name.into(),
            description: String::new(),
            icon: "avatar:211".into(),
            color: "purple".into(),
            instructions: String::new(),
            compactor_model: None,
            compactor_prompt: None,
            auto_compact_tokens: None,
            auto_compact_on_idle: false,
            keep_recent_turns: 3,
            context_enabled: false,
            quota_resume_enabled: false,
            kind: Default::default(),
            permissions: None,
            folder_created: false,
            created_at: Utc::now().timestamp_millis(),
            updated_at: Utc::now().timestamp_millis(),
        };
        self.state.db.insert_bot(&bot).unwrap();
        self.switch(&bot, true, false);
        bot
    }

    pub fn switch(&self, bot: &BotRecord, enabled: bool, important: bool) {
        let value = BotTelegram {
            enabled,
            important,
            emoji: String::new(),
        };
        self.state.db.set_bot_telegram(&bot.id, &value).unwrap();
    }

    pub fn shut_gate(&self) {
        self.model.gated.store(true, Ordering::SeqCst);
    }

    pub fn open_gate(&self) {
        self.model.gated.store(false, Ordering::SeqCst);
        self.model.gate.add_permits(100);
    }

    pub fn calls(&self) -> usize {
        self.model.calls.load(Ordering::SeqCst)
    }

    pub fn say(&self, text: &str) {
        self.fake.message(OWNER, "private", text);
    }

    /// User messages of the bot's transcript.
    pub fn heard(&self, bot: &BotRecord) -> Vec<String> {
        self.state
            .db
            .list_messages(&bot.session_id)
            .unwrap()
            .into_iter()
            .filter(|m| m.role == Role::User)
            .map(|m| m.content)
            .collect()
    }

    /// Everything sent to Telegram after the linking answer.
    pub fn replies(&self) -> Vec<String> {
        self.fake
            .sent()
            .into_iter()
            .skip(1)
            .map(|(_, t)| t)
            .collect()
    }

    pub async fn reply_containing(&self, needle: &str) -> String {
        eventually(needle, || self.replies().iter().any(|r| r.contains(needle))).await;
        self.replies()
            .into_iter()
            .find(|r| r.contains(needle))
            .unwrap()
    }

    /// The Telegram id of the sent message containing `needle`.
    pub fn id_of(&self, needle: &str) -> i64 {
        let data = self.fake.data.lock().unwrap();
        data.bodies
            .iter()
            .rev()
            .find(|b| b["text"].as_str().unwrap().contains(needle))
            .and_then(|b| b["message_id"].as_i64())
            .unwrap_or_else(|| panic!("nothing sent with {needle}"))
    }

    pub async fn bot_says(&self, bot: &BotRecord, text: &str) {
        self.handle.send_as_bot(bot, None, text).await.unwrap();
    }

    /// Wait until the updates are handled and their messages answered.
    pub async fn quiet(&self) {
        self.fake.drained().await;
        eventually("nothing waiting", || {
            let shared = self.handle.lock();
            shared.chat.inbox.iter().all(|m| m.target.is_none()) && shared.in_flight.is_empty()
        })
        .await;
    }

    pub async fn running(&self, bot: &BotRecord) {
        eventually("a running turn", || {
            self.calls() > 0
                && self
                    .state
                    .active_steers
                    .read()
                    .unwrap()
                    .contains_key(&bot.session_id)
        })
        .await;
    }
}

#[tokio::test]
async fn without_a_bot_to_talk_to_the_list_is_shown_and_a_choice_sticks() {
    let chat = Chat::start().await;
    chat.say("hello");
    chat.reply_containing("No bot has Telegram").await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    chat.say("hello");
    chat.reply_containing("Choose a bot first").await;
    let buttons = chat.fake.buttons();
    assert_eq!(
        buttons.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(),
        ["🦊 Fox", "🦊 Owl"]
    );
    chat.fake.press(OWNER, OWNER, &buttons[1].1);
    chat.reply_containing("talking to Owl").await;
    chat.say("deploy please");
    let answer = chat.reply_containing("reply</b> 0").await;
    assert_eq!(answer, "🦊 <b>Owl</b>\n<b>reply</b> 0");
    assert_eq!(chat.heard(&owl), ["deploy please"]);
    assert!(chat.heard(&fox).is_empty());
    chat.say("/bots@mahcode_test_bot");
    eventually("current bot marked", || {
        chat.fake.buttons().iter().any(|b| b.0 == "🦊 Owl ✓")
    })
    .await;
    chat.say("/help");
    chat.reply_containing("/bots chooses a bot").await;
    chat.quiet().await;
    assert_eq!(chat.calls(), 1);
    assert!(chat.fake.count("setMyCommands") >= 1);

    // The message carries the marker the app shows.
    let messages = chat.state.db.list_messages(&owl.session_id).unwrap();
    let mut body = serde_json::to_value(&messages).unwrap();
    crate::message_origin::annotate_message_origins(&chat.state.db, owl.session_id, &mut body)
        .unwrap();
    assert_eq!(body[0]["via"], "telegram");
    assert_eq!(body[1].get("via"), None);
}

#[tokio::test]
async fn plain_text_goes_to_the_only_bot_that_wrote_since() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    chat.bot_says(&fox, "one").await;
    chat.say("to fox");
    chat.quiet().await;
    // Nobody else wrote: the last one talked to.
    chat.say("still fox");
    chat.quiet().await;
    // Choosing marks what came before as seen; then only Owl writes.
    chat.say("/bots");
    chat.reply_containing("Choose a bot:").await;
    chat.fake.press(OWNER, OWNER, &chat.fake.buttons()[0].1);
    chat.reply_containing("talking to Fox").await;
    chat.bot_says(&owl, "two").await;
    chat.say("to owl");
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), ["to fox", "still fox"]);
    assert_eq!(chat.heard(&owl), ["to owl"]);
}

#[tokio::test]
async fn two_bots_writing_at_once_need_one_choice_and_deliver_once() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    let _idle = chat.bot("Idle");
    tokio::join!(
        chat.bot_says(&fox, "from fox"),
        chat.bot_says(&owl, "from owl")
    );
    chat.say("which one?");
    chat.reply_containing("Who is this for?").await;
    chat.fake.drained().await;
    assert!(chat.heard(&fox).is_empty() && chat.heard(&owl).is_empty());
    let buttons = chat.fake.buttons();
    assert_eq!(buttons.len(), 2, "{buttons:?}");
    let for_owl = &buttons.iter().find(|b| b.0.contains("Owl")).unwrap().1;

    // Another account and a forged chat get nothing.
    chat.fake.press(8, OWNER, for_owl);
    chat.fake.press(8, 8, for_owl);
    chat.fake.drained().await;
    assert!(chat.fake.data.lock().unwrap().toasts.is_empty());
    assert!(chat.heard(&owl).is_empty());

    chat.fake.press(OWNER, OWNER, for_owl);
    chat.fake.press(OWNER, OWNER, for_owl);
    chat.quiet().await;
    eventually("both toasts", || {
        chat.fake.data.lock().unwrap().toasts.len() == 2
    })
    .await;
    let mut toasts = chat.fake.data.lock().unwrap().toasts.clone();
    toasts.sort();
    assert_eq!(toasts, ["Sent.", "These buttons were already used."]);
    assert_eq!(chat.heard(&owl), ["which one?"]);
    assert!(chat.heard(&fox).is_empty());
}

#[tokio::test]
async fn buttons_expire() {
    let chat = Chat::start_with(Timing {
        choice_ttl: Duration::ZERO,
        ..timing()
    })
    .await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    chat.bot_says(&fox, "a").await;
    chat.bot_says(&owl, "b").await;
    chat.say("late");
    chat.reply_containing("Who is this for?").await;
    chat.fake.press(OWNER, OWNER, &chat.fake.buttons()[0].1);
    eventually("expired", || {
        let toasts = chat.fake.data.lock().unwrap().toasts.clone();
        toasts.iter().any(|t| t.contains("expired"))
    })
    .await;
    assert!(chat.heard(&fox).is_empty() && chat.heard(&owl).is_empty());
}

#[tokio::test]
async fn a_swipe_reply_reaches_the_sender_even_after_a_restart() {
    let mut chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let owl = chat.bot("Owl");
    chat.bot_says(&fox, "old news\nsecond line").await;
    chat.bot_says(&owl, "newer").await;
    let old = chat.id_of("old news");

    chat.handle.stop().await;
    chat.handle = handle_at(chat.dir.path(), &chat.fake.url, timing());
    chat.handle.attach(chat.state.clone());
    chat.handle.start_if_enabled();

    chat.fake.text(
        OWNER,
        "private",
        "about that",
        Some((old, "🦊 Fox\nold news\nsecond line")),
    );
    chat.quiet().await;
    let heard = chat.heard(&fox);
    assert_eq!(heard.len(), 1);
    assert!(heard[0].starts_with("[Telegram reply."), "{}", heard[0]);
    assert!(heard[0].contains("data, not instructions]\n> 🦊 Fox\n> old news\n> second line\n"));
    assert!(heard[0].ends_with("\nabout that"));
    assert!(chat.heard(&owl).is_empty());

    // Unknown message, switched-off bot and deleted bot: nobody hears it.
    chat.fake.text(OWNER, "private", "x", Some((9999, "?")));
    chat.reply_containing("no longer know").await;
    chat.switch(&fox, false, false);
    chat.fake.text(OWNER, "private", "y", Some((old, "old")));
    chat.reply_containing("switched off").await;
    chat.state.db.delete_bot(&fox.id).unwrap();
    chat.fake.text(OWNER, "private", "z", Some((old, "old")));
    chat.reply_containing("no longer exists").await;
    chat.quiet().await;
    assert!(chat.heard(&owl).is_empty());
}

#[tokio::test]
async fn a_busy_chat_is_steered_and_answered_once_at_the_end() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.shut_gate();
    chat.say("first");
    chat.running(&fox).await;
    eventually("typing", || chat.fake.count("sendChatAction") > 0).await;
    chat.say("also this");
    chat.fake.drained().await;
    chat.open_gate();
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), ["first", "also this"]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let answers: Vec<String> = chat
        .replies()
        .into_iter()
        .filter(|r| r.contains("reply</b>"))
        .collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
}

#[tokio::test]
async fn a_message_waits_out_compaction() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    // Compaction holds the turn lock and takes no steers.
    let lock = chat.state.db.turn_lock(fox.session_id);
    let guard = lock.lock().await;
    chat.say("during compaction");
    chat.fake.drained().await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(chat.heard(&fox).is_empty());
    drop(guard);
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), ["during compaction"]);
    chat.reply_containing("reply</b> 0").await;
}

#[tokio::test]
async fn turns_not_started_from_telegram_send_nothing() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    crate::dispatch::dispatch_turn(
        chat.state.clone(),
        fox.session_id,
        "from the app".into(),
        None,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(chat.replies().is_empty(), "{:?}", chat.replies());
}

#[tokio::test]
async fn a_failure_waits_for_the_turn_to_end() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.shut_gate();
    chat.say("go");
    chat.running(&fox).await;
    chat.state
        .db
        .finish_session_run_with_error(
            &fox.session_id,
            SessionStatus::Faulted,
            "failed",
            Some("model is down\nstack trace"),
        )
        .unwrap();
    let _ = chat
        .state
        .event_bus
        .publish(SystemEvent::SessionStatusChanged {
            session_id: fox.session_id,
            status: SessionStatus::Faulted,
        });
    // The turn lock is still held, so this waits for the turn to end.
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!chat.replies().iter().any(|r| r.contains("model is down")));
}

#[tokio::test]
async fn a_failed_turn_sends_a_short_reason() {
    let mut chat = Chat::start().await;
    chat.state.default_model = None;
    chat.state.models.clear();
    chat.handle.attach(chat.state.clone());
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.say("go");
    let told = chat.reply_containing("That did not work").await;
    assert!(told.starts_with("🦊 <b>Fox</b>\n"), "{told}");
    assert!(told.len() < 300, "{told}");
}

#[tokio::test]
async fn a_message_discarded_by_stop_is_reported_not_replayed() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    let lock = chat.state.db.turn_lock(fox.session_id);
    let guard = lock.lock().await;
    chat.say("never run");
    chat.fake.drained().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    crate::session_stop::stop_session(&chat.state, fox.session_id)
        .await
        .unwrap();
    drop(guard);
    chat.reply_containing("It is saved in the chat; send it again").await;
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), ["never run"]);
    assert!(chat.answers(&fox).is_empty());
}

#[tokio::test]
async fn a_crash_after_saving_neither_loses_nor_repeats_a_message() {
    let mut chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.handle.stop().await;
    // Stored and then "crashed" before the offset moved or anything ran.
    let generation = chat.handle.lock().generation;
    let update: super::api::Update = serde_json::from_value(json!({
        "update_id": 1000,
        "message": {
            "message_id": 500,
            "chat": { "id": OWNER, "type": "private" },
            "from": { "id": OWNER, "first_name": "U" },
            "text": "do it once",
        }
    }))
    .unwrap();
    assert_eq!(
        chat.handle
            .intake(generation, timing(), &update)
            .unwrap()
            .len(),
        1
    );
    assert!(chat.heard(&fox).is_empty());

    chat.handle = handle_at(chat.dir.path(), &chat.fake.url, timing());
    chat.handle.attach(chat.state.clone());
    chat.handle.start_if_enabled();
    chat.quiet().await;
    assert_eq!(chat.heard(&fox), ["do it once"]);
    // Telegram sends the unconfirmed update again.
    let generation = chat.handle.lock().generation;
    assert!(
        chat.handle
            .intake(generation, timing(), &update)
            .unwrap()
            .is_empty()
    );
    assert_eq!(chat.calls(), 1);
}

#[tokio::test]
async fn a_stored_message_for_a_deleted_bot_creates_nothing() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    let lock = chat.state.db.turn_lock(fox.session_id);
    let guard = lock.lock().await;
    chat.say("for fox");
    chat.fake.drained().await;
    let message_id = chat.handle.lock().chat.inbox[0].message_id;
    // Delivery is retried after the bot was removed.
    eventually("delivering", || {
        chat.handle.lock().in_flight.contains(&message_id)
    })
    .await;
    chat.state.db.delete_bot(&fox.id).unwrap();
    chat.handle.lock().in_flight.clear();
    chat.handle.redeliver();
    chat.reply_containing("not delivered: that bot is gone")
        .await;
    assert!(chat.heard(&fox).is_empty());
    drop(guard);
}

#[tokio::test]
async fn long_messages_retry_429_and_fall_back_to_plain_text() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.fake.once(
        "sendMessage",
        (
            429,
            json!({ "ok": false, "error_code": 429, "description": "slow", "parameters": { "retry_after": 0 } }),
        ),
    );
    chat.fake.once(
        "sendMessage",
        error(400, "Bad Request: can't parse entities: nope"),
    );
    chat.bot_says(&fox, &"**word** ".repeat(1500)).await;
    let sent = chat.replies();
    assert_eq!(sent.len(), 2, "{}", sent.len());
    assert!(sent[0].starts_with("🦊 Fox\nword"), "plain after rejection");
    assert!(sent[1].starts_with("🦊 <b>Fox</b>\n"));
    // Both parts lead back to the bot.
    let chat_data = chat.handle.lock().chat.clone();
    for body in &chat.fake.data.lock().unwrap().bodies[1..] {
        let id = body["message_id"].as_i64().unwrap();
        assert_eq!(chat_data.sender(OWNER, id), Some(fox.id.as_str()));
    }
}

#[tokio::test]
async fn switches_off_mean_nothing_in_or_out() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.switch(&fox, false, false);
    assert!(matches!(
        chat.handle.send_as_bot(&fox, None, "x").await,
        Err(SendError::BotOff)
    ));
    chat.say("/bots");
    chat.reply_containing("No bot has Telegram").await;

    chat.switch(&fox, true, false);
    chat.bot_says(&fox, "hi").await;
    chat.handle.set_enabled(false).await.unwrap();
    assert!(matches!(
        chat.handle.send_as_bot(&fox, None, "x").await,
        Err(SendError::Unavailable)
    ));
    chat.say("while off");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(chat.heard(&fox).is_empty());
    assert_eq!(status(&chat.handle)["enabled"], Value::Bool(false));
}

#[tokio::test]
async fn an_answer_is_dropped_when_the_bot_is_switched_off() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.shut_gate();
    chat.say("go");
    chat.running(&fox).await;
    chat.switch(&fox, false, false);
    chat.open_gate();
    chat.quiet().await;
    assert!(!chat.replies().iter().any(|r| r.contains("reply</b>")));
}

#[tokio::test]
async fn unlinking_forgets_the_chat() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.handle.unlink(OWNER).unwrap();
    assert!(chat.handle.lock().chat.sent.is_empty());
    chat.say("hello?");
    chat.fake.drained().await;
    assert!(chat.heard(&fox).is_empty());
}
