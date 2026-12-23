//! Connection, linking and poll-loop behaviour against [`super::fake`].

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::fake::{BOT_USERNAME, FakeTelegram, TOKEN, error, eventually};
use super::{TelegramError, TelegramHandle, Timing};

#[path = "tests_security.rs"]
mod security;

pub(super) fn timing() -> Timing {
    Timing {
        poll_secs: 0,
        backoff_start: Duration::from_millis(20),
        backoff_max: Duration::from_millis(40),
        conflict_retry: Duration::from_millis(30),
        code_ttl: Duration::from_secs(600),
        reply_window: Duration::from_secs(60),
        choice_ttl: Duration::from_secs(600),
        tick: Duration::from_millis(20),
    }
}

pub(super) fn handle_at(dir: &Path, url: &str, timing: Timing) -> TelegramHandle {
    let handle = TelegramHandle::default();
    handle.configure_with(dir.join("telegram"), url.to_string(), timing);
    handle
}

pub(super) struct Fixture {
    pub fake: FakeTelegram,
    pub dir: TempDir,
    pub handle: TelegramHandle,
}

async fn fixture_with(timing: Timing) -> Fixture {
    let fake = FakeTelegram::start().await;
    let dir = TempDir::new().unwrap();
    let handle = handle_at(dir.path(), &fake.url, timing);
    Fixture { fake, dir, handle }
}

pub(super) async fn fixture() -> Fixture {
    fixture_with(timing()).await
}

pub(super) fn status(handle: &TelegramHandle) -> Value {
    handle.status_json(true)
}

pub(super) async fn wait_state(handle: &TelegramHandle, state: &str) {
    eventually(state, || status(handle)["state"] == state).await;
}

fn code(handle: &TelegramHandle) -> String {
    let status = status(handle);
    let url = status["link"]["url"].as_str().expect("a linking code");
    url.split_once("?start=").unwrap().1.to_string()
}

pub(super) async fn connected() -> Fixture {
    let f = fixture().await;
    f.handle.connect(TOKEN).await.unwrap();
    wait_state(&f.handle, "connected").await;
    f
}

async fn linked() -> Fixture {
    let f = connected().await;
    f.fake
        .message(7, "private", &format!("/start {}", code(&f.handle)));
    wait_state(&f.handle, "linked").await;
    f.fake.drained().await;
    f
}

#[tokio::test]
async fn connect_shows_the_bot_and_a_linking_code() {
    let f = connected().await;
    let view = status(&f.handle);
    assert_eq!(
        view["bot"],
        json!({ "name": "Mahcode", "username": BOT_USERNAME })
    );
    let url = view["link"]["url"].as_str().unwrap();
    assert!(url.starts_with(&format!("https://t.me/{BOT_USERNAME}?start=")));
    // 128 random bits in base64url.
    assert_eq!(code(&f.handle).len(), 22);
    let rows = view["link"]["qr"].as_array().unwrap();
    assert!(rows.len() >= 21);
    assert_eq!(rows[0].as_str().unwrap().len(), rows.len());
    assert!(view["link"]["expires_at"].as_i64().unwrap() > chrono::Utc::now().timestamp() + 590);
}

#[tokio::test]
async fn bad_and_malformed_tokens_store_nothing() {
    let f = fixture().await;
    let wrong = f.handle.connect("999:wrong").await.unwrap_err();
    assert!(matches!(wrong, TelegramError::BadToken), "{wrong}");
    for bad in ["", "nope", "1:../x", "1:a/getMe?"] {
        let malformed = f.handle.connect(bad).await.unwrap_err();
        assert!(matches!(malformed, TelegramError::MalformedToken), "{bad}");
    }
    assert_eq!(status(&f.handle)["state"], "not_connected");
    assert!(!f.dir.path().join("telegram/token").exists());
}

#[tokio::test]
async fn start_with_the_code_links_the_sender_once() {
    let f = connected().await;
    let code = code(&f.handle);
    f.fake.message(7, "private", &format!("/start {code}"));
    wait_state(&f.handle, "linked").await;
    f.fake.drained().await;
    let view = status(&f.handle);
    assert_eq!(view["accounts"][0]["user_id"], "7");
    assert_eq!(view["accounts"][0]["username"], "user7");
    assert_eq!(view["link"], Value::Null);

    f.fake.message(8, "private", &format!("/start {code}"));
    f.fake.drained().await;
    assert_eq!(status(&f.handle)["accounts"].as_array().unwrap().len(), 1);
    let sent = f.fake.sent();
    assert_eq!(sent.len(), 2);
    assert!(sent[0].1.starts_with("Linked"));
    assert_eq!(sent[1].0, 8);
    assert!(sent[1].1.contains("not valid or has expired"));
    assert!(matches!(
        f.handle.renew_code(),
        Err(TelegramError::AlreadyLinked)
    ));
}

#[tokio::test]
async fn wrong_codes_get_one_rate_limited_answer_and_renewal_replaces_the_code() {
    let f = connected().await;
    let old = code(&f.handle);
    f.handle.renew_code().unwrap();
    assert_ne!(code(&f.handle), old);
    for _ in 0..3 {
        f.fake.message(8, "private", &format!("/start {old}"));
    }
    for sender in 9..20 {
        f.fake.message(sender, "private", "/start guess");
    }
    f.fake.drained().await;
    let sent = f.fake.sent();
    assert_eq!(sent.len(), 5, "{sent:?}");
    assert_eq!(sent.iter().filter(|(chat, _)| *chat == 8).count(), 1);
    assert_eq!(status(&f.handle)["state"], "connected");
}

#[tokio::test]
async fn an_expired_code_does_not_link() {
    let f = fixture_with(Timing {
        code_ttl: Duration::from_millis(200),
        ..timing()
    })
    .await;
    f.handle.connect(TOKEN).await.unwrap();
    let code = code(&f.handle);
    wait_state(&f.handle, "connected").await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(status(&f.handle)["link"], Value::Null);
    f.fake.message(7, "private", &format!("/start {code}"));
    f.fake.drained().await;
    assert_eq!(status(&f.handle)["state"], "connected");
    assert!(f.fake.sent()[0].1.contains("expired"));
}

#[tokio::test]
async fn unlinked_senders_and_groups_are_ignored() {
    let f = connected().await;
    let code = code(&f.handle);
    f.fake.message(8, "private", "hello");
    f.fake.message(8, "private", "/start");
    f.fake.message(8, "private", "/help");
    f.fake.message(8, "group", &format!("/start {code}"));
    f.fake.message(8, "supergroup", &format!("/start {code}"));
    f.fake.drained().await;
    assert!(f.fake.sent().is_empty());
    assert_eq!(status(&f.handle)["state"], "connected");
}

#[tokio::test]
async fn a_linked_account_gets_short_answers() {
    let f = linked().await;
    f.fake.message(7, "private", "/help");
    f.fake.message(7, "private", "/start@mahcode_test_bot");
    f.fake.message(7, "private", "please deploy");
    f.fake.message(7, "group", "please deploy");
    f.fake.drained().await;
    let sent = f.fake.sent();
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert_eq!(sent[1].1, sent[2].1);
    assert!(sent[3].1.contains("coming next"));
}

#[tokio::test]
async fn test_message_unlink_and_switch() {
    let f = linked().await;
    f.handle.send_test().await.unwrap();
    assert_eq!(f.fake.sent().last().unwrap().0, 7);

    f.handle.set_enabled(false).await.unwrap();
    assert_eq!(status(&f.handle)["enabled"], false);
    assert!(matches!(
        f.handle.send_test().await,
        Err(TelegramError::Disabled)
    ));
    tokio::time::sleep(Duration::from_millis(60)).await;
    let polls = f.fake.count("getUpdates");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(f.fake.count("getUpdates"), polls);

    f.handle.set_enabled(true).await.unwrap();
    wait_state(&f.handle, "linked").await;
    f.handle.unlink(7).unwrap();
    assert_eq!(status(&f.handle)["state"], "connected");
    assert!(matches!(f.handle.unlink(7), Err(TelegramError::NotLinked)));
    assert!(matches!(
        f.handle.send_test().await,
        Err(TelegramError::NotLinked)
    ));
}

#[tokio::test]
async fn a_restart_keeps_the_link_and_never_repeats_an_update() {
    let f = linked().await;
    f.fake.message(7, "private", "once");
    f.fake.drained().await;
    let replies = f.fake.sent().len();
    f.handle.stop();
    tokio::time::sleep(Duration::from_millis(40)).await;
    let before = f.fake.data.lock().unwrap().offsets.len();

    let restarted = handle_at(f.dir.path(), &f.fake.url, timing());
    restarted.start_if_enabled();
    wait_state(&restarted, "linked").await;
    f.fake.drained().await;
    // Ids 1 (/start) and 2 ("once") are confirmed by the first poll.
    assert_eq!(f.fake.data.lock().unwrap().offsets[before], 3);
    assert_eq!(f.fake.sent().len(), replies);
}

#[tokio::test]
async fn disconnect_stops_polling_and_removes_the_token() {
    let f = linked().await;
    f.handle.disconnect().await.unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;
    let polls = f.fake.count("getUpdates");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(f.fake.count("getUpdates"), polls);
    let view = status(&f.handle);
    assert_eq!(view["state"], "not_connected");
    assert_eq!(view["accounts"], json!([]));
    assert!(!f.dir.path().join("telegram/token").exists());
    let restarted = handle_at(f.dir.path(), &f.fake.url, timing());
    restarted.start_if_enabled();
    assert_eq!(status(&restarted)["state"], "not_connected");
}

#[tokio::test]
async fn rate_limits_wait_for_retry_after() {
    let f = fixture().await;
    f.fake.once(
        "getUpdates",
        (
            429,
            json!({ "ok": false, "error_code": 429, "description": "Too Many Requests",
                    "parameters": { "retry_after": 1 } }),
        ),
    );
    f.handle.connect(TOKEN).await.unwrap();
    wait_state(&f.handle, "error").await;
    assert_eq!(status(&f.handle)["error"]["code"], "rate_limited");
    wait_state(&f.handle, "connected").await;
    let data = f.fake.data.lock().unwrap();
    let polls: Vec<_> = data.calls.iter().filter(|c| c.0 == "getUpdates").collect();
    assert!(polls[1].1 - polls[0].1 >= Duration::from_secs(1));
}

#[tokio::test]
async fn server_errors_back_off_and_recover() {
    let f = fixture().await;
    f.fake.once("getUpdates", (502, json!("bad gateway")));
    f.handle.connect(TOKEN).await.unwrap();
    wait_state(&f.handle, "error").await;
    assert_eq!(status(&f.handle)["error"]["code"], "network");
    wait_state(&f.handle, "connected").await;
    assert_eq!(status(&f.handle)["error"], Value::Null);
}

#[tokio::test]
async fn a_revoked_token_stops_polling_until_replaced() {
    let f = linked().await;
    f.fake.always("getUpdates", error(401, "Unauthorized"));
    wait_state(&f.handle, "error").await;
    assert_eq!(status(&f.handle)["error"]["code"], "token_rejected");
    let polls = f.fake.count("getUpdates");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(f.fake.count("getUpdates"), polls);

    f.fake.data.lock().unwrap().always.clear();
    f.handle.connect(TOKEN).await.unwrap();
    // The same bot keeps its linked account.
    wait_state(&f.handle, "linked").await;
}

#[tokio::test]
async fn conflicts_are_explained_and_the_webhook_is_left_alone() {
    for (description, expected) in [
        (
            "Conflict: terminated by other getUpdates request",
            "conflict",
        ),
        (
            "Conflict: can't use getUpdates method while webhook is active",
            "webhook",
        ),
    ] {
        let f = fixture().await;
        f.fake.always("getUpdates", error(409, description));
        f.handle.connect(TOKEN).await.unwrap();
        wait_state(&f.handle, "error").await;
        assert_eq!(status(&f.handle)["error"]["code"], expected);
        eventually("a retry", || f.fake.count("getUpdates") > 1).await;
        assert_eq!(f.fake.count("deleteWebhook"), 0);
    }
}

#[tokio::test]
async fn a_blocked_bot_is_reported_without_losing_the_link() {
    let f = linked().await;
    f.fake.once(
        "sendMessage",
        error(403, "Forbidden: bot was blocked by the user"),
    );
    assert!(f.handle.send_test().await.is_err());
    let view = status(&f.handle);
    assert_eq!(view["state"], "linked");
    assert_eq!(view["error"]["code"], "blocked");
    f.fake.message(7, "private", "back");
    f.fake.drained().await;
    assert_eq!(status(&f.handle)["error"], Value::Null);
}
