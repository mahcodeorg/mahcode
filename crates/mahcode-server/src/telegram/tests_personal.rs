//! The second Telegram bot: invitations, and above all that a personal bot
//! and its person only ever hear each other.

use std::time::Duration;

use axum::http::{Method, StatusCode};
use chrono::Utc;
use mahcode_core::{MessageId, Role, Session};
use serde_json::{Value, json};

use super::{Chat, OWNER};
use crate::db::ProjectRecord;
use crate::db_bots::BotRecord;
use crate::personal::{BotKind, BotPermissions};
use crate::telegram::fake::{BOT_USERNAME2, FakeTelegram, TOKEN, TOKEN2, eventually};
use crate::telegram::tests::{handle_at, timing, wait_state};
use crate::telegram::{TelegramError, TelegramHandle, Timing, tool};

#[path = "tests_access.rs"]
mod access;
#[path = "tests_bot_messages.rs"]
mod bot_messages;
#[path = "tests_personal_chat.rs"]
mod chatting;
#[path = "tests_voice.rs"]
mod voice;
#[path = "tests_private.rs"]
mod private;
#[path = "tests_reply_images.rs"]
mod reply_images;

const ANNA: i64 = 11;
const BEN: i64 = 12;

/// A new bot's switches. Windows refuses a locked bot's turns, so there the
/// fixture's bots are unlocked and the tests of the lock run on Unix only.
fn fixture_permissions() -> BotPermissions {
    let mut permissions = BotPermissions::new_bot();
    if cfg!(windows) {
        permissions.files = true;
        permissions.files_elsewhere = true;
    }
    permissions
}

struct Both {
    chat: Chat,
    /// The personal bot's side of the fake server.
    pal: FakeTelegram,
}

impl Both {
    async fn start_with(timing: Timing) -> Self {
        let chat = Chat::start_with(timing).await;
        let pal = chat.fake.second();
        chat.handle.personal().connect(TOKEN2).await.unwrap();
        wait_state(&chat.handle.personal(), "connected").await;
        Self { chat, pal }
    }

    async fn start() -> Self {
        Self::start_with(timing()).await
    }

    fn personal(&self) -> TelegramHandle {
        self.chat.handle.personal()
    }

    /// A personal bot with its own folder.
    fn bot(&self, name: &str) -> BotRecord {
        let db = &self.chat.state.db;
        let folder = self.chat.dir.path().join(format!("folder-{name}"));
        std::fs::create_dir_all(&folder).unwrap();
        let project = format!("home-{name}");
        db.insert_personal_project(&ProjectRecord {
            id: project.clone(),
            path: folder.to_string_lossy().into_owned(),
            name: name.into(),
            created_at: Utc::now(),
        })
        .unwrap();
        let session = db
            .insert_session(&Session::new("Code", &project, None))
            .unwrap();
        let bot = BotRecord {
            id: format!("pal-{name}"),
            project_id: project,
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
            kind: BotKind::Personal,
            permissions: Some(fixture_permissions()),
            folder_created: true,
            created_at: Utc::now().timestamp_millis(),
            updated_at: Utc::now().timestamp_millis(),
        };
        db.insert_bot(&bot).unwrap();
        bot
    }

    fn view(&self, bot: &BotRecord) -> Value {
        let all = self.personal().bots_json(&self.chat.state.db);
        let found = all.as_array().unwrap().iter().find(|b| b["bot_id"] == bot.id);
        found.unwrap().clone()
    }

    /// Invite to `bot` and return the code of the link.
    fn invite(&self, bot: &BotRecord) -> String {
        self.personal().invite(&self.chat.state.db, &bot.id).unwrap();
        let url = self.view(bot)["invite"]["url"].as_str().unwrap().to_string();
        let prefix = format!("https://t.me/{BOT_USERNAME2}?start=");
        url.strip_prefix(&prefix).unwrap().to_string()
    }

    fn write(&self, user: i64, text: &str) {
        self.pal.message(user, "private", text);
    }

    async fn pair(&self, user: i64, bot: &BotRecord) {
        let code = self.invite(bot);
        self.write(user, &format!("/start {code}"));
        eventually("paired", || !self.view(bot)["paired"].is_null()).await;
        self.told(user, "You're paired").await;
    }

    /// What the personal bot sent to `user`.
    fn to(&self, user: i64) -> Vec<String> {
        let sent = self.pal.sent();
        sent.into_iter()
            .filter(|(chat, _)| *chat == user)
            .map(|(_, text)| text)
            .collect()
    }

    async fn told(&self, user: i64, needle: &str) -> String {
        eventually(needle, || self.to(user).iter().any(|t| t.contains(needle))).await;
        self.to(user)
            .into_iter()
            .find(|t| t.contains(needle))
            .unwrap()
    }

    /// Let queued updates and turns finish.
    async fn settle(&self) {
        self.pal.drained().await;
        self.chat.fake.drained().await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

#[tokio::test]
async fn an_invitation_pairs_once_and_greets_by_name() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let code = both.invite(&nova);
    assert_eq!(code.len(), 22);
    let view = both.view(&nova);
    assert!(view["invite"]["qr"].as_array().unwrap().len() >= 21);
    let week = 7 * 24 * 3600;
    let expires = view["invite"]["expires_at"].as_i64().unwrap();
    // The test timing shortens it; the default is a week.
    assert!(expires > Utc::now().timestamp() + 590);
    assert_eq!(Timing::default().invite_ttl.as_secs(), week);

    both.write(ANNA, &format!("/start {code}"));
    let greeting = both.told(ANNA, "Hi, I'm Nova").await;
    assert!(greeting.contains("can read our chat in the app"), "{greeting}");
    let view = both.view(&nova);
    assert_eq!(view["paired"]["name"], "User11");
    assert!(view["invite"].is_null());

    both.write(BEN, &format!("/start {code}"));
    both.told(BEN, "not valid").await;
    both.settle().await;
    assert_eq!(both.view(&nova)["paired"]["name"], "User11");
    assert_eq!(both.to(ANNA).len(), 1);
    assert!(matches!(
        both.personal().invite(&both.chat.state.db, &nova.id),
        Err(TelegramError::BotPaired)
    ));
}

#[tokio::test]
async fn replaced_cancelled_and_expired_links_all_get_the_same_answer() {
    let both = Both::start_with(Timing {
        invite_ttl: Duration::from_secs(0),
        reply_window: Duration::from_millis(1),
        ..timing()
    })
    .await;
    let nova = both.bot("Nova");
    // Expired at once.
    both.personal().invite(&both.chat.state.db, &nova.id).unwrap();
    assert!(both.view(&nova)["invite"].is_null());
    let code = both.personal().lock().stored.invites[&nova.id].code.clone();
    both.write(ANNA, &format!("/start {code}"));
    let expired = both.told(ANNA, "not valid").await;

    let both = Both::start_with(Timing {
        reply_window: Duration::from_millis(1),
        ..timing()
    })
    .await;
    let nova = both.bot("Nova");
    let old = both.invite(&nova);
    let new = both.invite(&nova);
    assert_ne!(old, new);
    both.write(ANNA, &format!("/start {old}"));
    assert_eq!(both.told(ANNA, "not valid").await, expired);
    both.personal().cancel_invite(&nova.id).unwrap();
    both.write(BEN, &format!("/start {new}"));
    assert_eq!(both.told(BEN, "not valid").await, expired);
    // Without a link a stranger hears nothing.
    both.write(13, "hello");
    both.write(13, "/start");
    both.settle().await;
    assert!(both.to(13).is_empty());
    assert!(both.view(&nova)["paired"].is_null());
}

#[tokio::test]
async fn one_account_has_one_personal_bot() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let iris = both.bot("Iris");
    both.pair(ANNA, &nova).await;
    let code = both.invite(&iris);
    both.write(ANNA, &format!("/start {code}"));
    both.told(ANNA, "already paired with Nova").await;
    assert!(both.view(&iris)["paired"].is_null());
    // The link still works for someone else.
    both.write(BEN, &format!("/start {code}"));
    both.told(BEN, "I'm Iris").await;
    assert_eq!(both.view(&nova)["paired"]["name"], "User11");
}

#[tokio::test]
async fn invitations_and_pairings_survive_a_restart() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let iris = both.bot("Iris");
    both.pair(ANNA, &nova).await;
    let code = both.invite(&iris);
    both.chat.handle.stop().await;

    let again = handle_at(both.chat.dir.path(), &both.chat.fake.url, timing());
    again.attach(both.chat.state.clone());
    again.start_if_enabled();
    both.write(BEN, &format!("/start {code}"));
    eventually("Ben greeted", || both.to(BEN).iter().any(|t| t.contains("Iris"))).await;
    let bots = again.personal().bots_json(&both.chat.state.db);
    let paired: Vec<&str> = bots
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["paired"]["name"].as_str())
        .collect();
    assert_eq!(paired.len(), 2);
}

#[tokio::test]
async fn one_token_cannot_be_both_bots() {
    let chat = Chat::start().await;
    let personal = chat.handle.personal();
    let refused = personal.connect(TOKEN).await.unwrap_err();
    assert!(matches!(refused, TelegramError::SameToken(_)), "{refused}");
    assert!(refused.to_string().contains("system bot"));
    assert!(!chat.dir.path().join("telegram-personal/token").exists());

    personal.connect(TOKEN2).await.unwrap();
    let refused = chat.handle.connect(TOKEN2).await.unwrap_err();
    assert!(refused.to_string().contains("personal bots"), "{refused}");
    // The system bot kept its own token and link.
    assert_eq!(
        std::fs::read_to_string(chat.dir.path().join("telegram/token")).unwrap(),
        TOKEN
    );
    assert_eq!(chat.handle.status_json(true)["state"], "linked");
}

#[tokio::test]
async fn either_bot_works_without_the_other() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    both.chat.handle.disconnect().await.unwrap();
    both.write(ANNA, "still there?");
    both.told(ANNA, "reply").await;
    assert_eq!(both.view(&nova)["paired"]["name"], "User11");

    both.chat.handle.connect(TOKEN).await.unwrap();
    both.personal().disconnect().await.unwrap();
    wait_state(&both.chat.handle, "connected").await;
    assert_eq!(both.personal().status_json(true)["state"], "not_connected");
    assert!(both.view(&nova)["paired"].is_null());
}

#[tokio::test]
async fn files_written_before_the_personal_bot_keep_their_shape() {
    let dir = tempfile::TempDir::new().unwrap();
    let system = dir.path().join("telegram");
    std::fs::create_dir_all(&system).unwrap();
    let state = json!({
        "enabled": true,
        "bot": { "id": 123456, "name": "Mahcode", "username": "mahcode_test_bot" },
        "links": { "7": { "chat_id": 7, "name": "Owner", "username": null, "linked_at": 1 } },
        "offset": 42,
        "offset_bot_id": 123456
    });
    let written = serde_json::to_string_pretty(&state).unwrap();
    std::fs::write(system.join("state.json"), &written).unwrap();
    std::fs::write(system.join("token"), TOKEN).unwrap();

    let fake = FakeTelegram::start().await;
    let handle = handle_at(dir.path(), &fake.url, timing());
    let view = handle.status_json(true);
    assert_eq!(view["state"], "connecting");
    assert_eq!(view["accounts"][0]["name"], "Owner");
    let stored = handle.lock().stored.clone();
    let saved = serde_json::to_value(&stored).unwrap();
    assert_eq!(saved, state);
    assert_eq!(handle.personal().status_json(true)["state"], "not_connected");
}

#[tokio::test]
async fn relay_clients_may_invite_and_unpair_but_not_connect() {
    use crate::relay_client::RelayCaller;
    use crate::telegram::tests::security::{BEARER, call};

    let both = Both::start().await;
    let nova = both.bot("Nova");
    let router = crate::routes::build_router_with_api_security(
        both.chat.state.clone(),
        Some(BEARER.into()),
        false,
    )
    .layer(axum::Extension(both.chat.handle.clone()))
    .layer(axum::Extension(RelayCaller {
        device_id: "phone".into(),
    }));
    let base = "/api/v1/telegram/personal";
    let invite = format!("{base}/bots/{}/invite", nova.id);
    let (code, text) = call(&router, Method::POST, &invite, None, true).await;
    assert_eq!(code, StatusCode::OK, "{text}");
    assert!(text.contains("?start="));
    assert!(!text.contains(TOKEN2));
    let (code, text) = call(&router, Method::DELETE, &invite, None, true).await;
    assert_eq!(code, StatusCode::OK);
    assert!(!text.contains("?start="));

    both.pair(ANNA, &nova).await;
    let pairing = format!("{base}/bots/{}/pairing", nova.id);
    let (code, _) = call(&router, Method::DELETE, &pairing, None, true).await;
    assert_eq!(code, StatusCode::OK);
    assert!(both.view(&nova)["paired"].is_null());

    for (method, uri, body) in [
        (Method::POST, "connect", Some(json!({ "token": TOKEN2 }))),
        (Method::POST, "disconnect", None),
        (Method::PUT, "enabled", Some(json!({ "enabled": true }))),
    ] {
        let uri = format!("{base}/{uri}");
        let (code, _) = call(&router, method, &uri, body, true).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "{uri}");
    }
    let missing = format!("{base}/bots/nope/invite");
    let (code, _) = call(&router, Method::POST, &missing, None, true).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

/// Text of the transcript's answers, for waiting on app turns.
fn answers(chat: &Chat, bot: &BotRecord) -> usize {
    let messages = chat.state.db.list_messages(&bot.session_id).unwrap();
    messages.iter().filter(|m| m.role == Role::Assistant).count()
}
