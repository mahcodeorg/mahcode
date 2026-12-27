//! Images of a bot's answer arrive in Telegram.

use std::path::PathBuf;

use mahcode_core::PermissionMode;

use super::*;
use crate::telegram::fake::error;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really";
const GIF: &[u8] = b"GIF89a not really";

fn write(chat: &Chat, name: &str, bytes: &[u8]) -> String {
    let path = chat.dir.path().join("proj").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

/// Everything that reached Telegram after the linking answer.
fn log(fake: &FakeTelegram) -> Vec<String> {
    fake.data.lock().unwrap().log[1..].to_vec()
}

fn uploads(chat: &Chat) -> Vec<(String, String)> {
    chat.fake.data.lock().unwrap().uploads.clone()
}

fn caption(upload: &str) -> String {
    if let Ok(body) = serde_json::from_str::<Value>(upload) {
        return body["caption"].as_str().unwrap().to_string();
    }
    let (_, rest) = upload.split_once("name=\"caption\"\r\n\r\n").unwrap();
    rest.split_once("\r\n--").unwrap().0.to_string()
}

/// A bot that has written, so plain text goes to it.
async fn fox(chat: &Chat) -> BotRecord {
    let bot = chat.bot("Fox");
    chat.bot_says(&bot, "hi").await;
    bot
}

/// Ask the bot and have it answer `markdown`; wait for `count` new messages.
async fn answer(chat: &Chat, markdown: &str, count: usize) -> Vec<String> {
    let before = log(&chat.fake).len();
    chat.model
        .answers
        .lock()
        .unwrap()
        .push_back(markdown.into());
    chat.say("show me");
    eventually("the answer", || log(&chat.fake).len() >= before + count).await;
    chat.quiet().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    log(&chat.fake).split_off(before)
}

#[tokio::test]
async fn text_and_photos_arrive_in_order_with_captions() {
    let chat = Chat::start().await;
    fox(&chat).await;
    let one = write(&chat, "one.png", PNG);
    write(&chat, "out/my shot.png", PNG);
    write(&chat, "move.gif", GIF);
    let markdown = format!(
        "First\n\n![a <chart>]({one})\n\n```\n![not](/x.png)\n```\n\n\
         ![two](out/my%20shot.png)\n![anim](move.gif)\nlast `![no](y.png)`"
    );
    let got = answer(&chat, &markdown, 6).await;
    assert_eq!(got.len(), 6, "{got:?}");
    assert!(got[0].ends_with("First"), "{got:?}");
    assert_eq!(got[1], "sendPhoto");
    assert!(got[2].contains("![not](/x.png)"), "{got:?}");
    assert_eq!(got[3..5], ["sendPhoto", "sendDocument"]);
    assert!(got[5].contains("<code>![no](y.png)</code>"), "{got:?}");
    assert_eq!(
        caption(&uploads(&chat)[0].1),
        "🦊 <b>Fox</b>\na &lt;chart&gt;"
    );
}

#[tokio::test]
async fn what_cannot_be_sent_leaves_a_note_without_paths() {
    let chat = Chat::start().await;
    fox(&chat).await;
    let outside = tempfile::TempDir::new().unwrap();
    let away = outside.path().join("away.png");
    std::fs::write(&away, PNG).unwrap();
    let away = away.to_string_lossy().into_owned();
    write(&chat, ".env.png", PNG);
    write(&chat, "text.png", b"just text");
    let markdown = format!(
        "start\n![gone](/no/such.png)\n![{away}]({away})\n![env](.env.png)\n\
         ![fake](text.png)\n![plain](http://example.test/a.png)\n![](file:///etc/passwd)\nend"
    );
    let got = answer(&chat, &markdown, 8).await;
    let notes: Vec<&str> = got[1..7]
        .iter()
        .map(|m| m.split_once('\n').unwrap().1)
        .collect();
    assert_eq!(
        notes,
        [
            "gone: image could not be sent",
            "Image could not be sent.",
            "env: image could not be sent",
            "fake: image could not be sent",
            "plain: image could not be sent",
            "Image could not be sent.",
        ]
    );
    assert!(got[0].ends_with("start") && got[7].ends_with("end"));
    assert!(uploads(&chat).is_empty());
}

#[tokio::test]
async fn telegram_fetches_https_images_and_refusals_fall_back() {
    let chat = Chat::start().await;
    fox(&chat).await;
    let got = answer(
        &chat,
        "![web](https://example.test/a.png) ![g](https://example.test/a.gif?x=1)",
        2,
    )
    .await;
    assert_eq!(got, ["sendPhoto", "sendDocument"]);
    let body: Value = serde_json::from_str(&uploads(&chat)[0].1).unwrap();
    assert_eq!(body["photo"], "https://example.test/a.png");
    assert_eq!(body["caption"], "🦊 <b>Fox</b>\nweb");

    // Refused as a photo: a document. Refused both ways: a note.
    let refusal = || error(400, "Bad Request: wrong file identifier/HTTP URL");
    chat.fake.once("sendPhoto", refusal());
    let got = answer(&chat, "![big](https://example.test/b.png)", 1).await;
    assert_eq!(got, ["sendDocument"]);
    chat.fake.once("sendPhoto", refusal());
    chat.fake.once("sendDocument", refusal());
    let got = answer(&chat, "a ![no](https://example.test/c.png) b", 3).await;
    assert!(got[1].ends_with("no: image could not be sent"), "{got:?}");
    assert!(got[2].ends_with('b'), "{got:?}");
}

#[tokio::test]
async fn an_image_the_tool_sent_this_turn_is_not_sent_again() {
    let chat = Chat::start().await;
    fox(&chat).await;
    let shot = write(&chat, "shot.png", PNG);
    chat.model.tools.lock().unwrap().push_back((
        "mcp__local-mahcode__send_telegram",
        json!({ "files": [shot] }),
    ));
    let markdown = format!("Here ![again]({shot}) done");
    let got = answer(&chat, &markdown, 3).await;
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(got[0], "sendPhoto");
    assert!(
        got[1].ends_with("Here") && got[2].ends_with("done"),
        "{got:?}"
    );

    // A later turn may show it again.
    let got = answer(&chat, &markdown, 3).await;
    assert_eq!(got[1], "sendPhoto", "{got:?}");
}

#[tokio::test]
async fn many_images_and_long_text_stay_ordered_and_capped() {
    let chat = Chat::start().await;
    fox(&chat).await;
    write(&chat, "a.png", PNG);
    let long = "word ".repeat(1200);
    let markdown = format!("{long}\n{}\n{long}", "![i](a.png) ".repeat(12));
    let got = answer(&chat, &markdown, 15).await;
    assert_eq!(got.len(), 15, "{got:?}");
    assert!(got[..2].iter().all(|m| m.contains("word")));
    assert!(got[2..12].iter().all(|m| m == "sendPhoto"));
    assert!(got[12..14].iter().all(|m| m.contains("word")));
    assert!(got[14].contains("2 more image(s) were left out"), "{got:?}");
}

#[tokio::test]
async fn failures_retries_and_a_restart_repeat_nothing() {
    let chat = Chat::start().await;
    fox(&chat).await;
    write(&chat, "a.png", PNG);
    write(&chat, "b.png", PNG);
    chat.fake.once(
        "sendPhoto",
        (
            429,
            json!({ "ok": false, "error_code": 429, "parameters": { "retry_after": 0 } }),
        ),
    );
    chat.fake.once(
        "sendPhoto",
        (200, json!({ "ok": true, "result": { "message_id": 900 } })),
    );
    chat.fake
        .once("sendPhoto", error(500, "Internal Server Error"));
    let got = answer(&chat, "one ![a](a.png) two ![b](b.png) three", 4).await;
    assert_eq!(got.len(), 4, "{got:?}");
    assert!(got[2].ends_with("b: image could not be sent"), "{got:?}");
    let calls = chat.fake.count("sendPhoto");
    assert_eq!(calls, 3);

    chat.handle.stop().await;
    let restarted = handle_at(chat.dir.path(), &chat.fake.url, timing());
    restarted.attach(chat.state.clone());
    restarted.start_if_enabled();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(chat.fake.count("sendPhoto"), calls);
    assert_eq!(log(&chat.fake).len(), 5);
}

#[tokio::test]
async fn ask_mode_approves_reply_images_like_tool_files() {
    let chat = Chat::start().await;
    let bot = fox(&chat).await;
    // Without "important events": the prompt still reaches the person.
    chat.state
        .db
        .set_session_permission_mode(&bot.session_id, Some(PermissionMode::Ask))
        .unwrap();
    let path = PathBuf::from(write(&chat, "a.png", PNG));
    let asked = || {
        let replies = chat.replies();
        replies
            .iter()
            .filter(|r| r.contains("Permission needed"))
            .count()
    };
    for (round, button) in [(1, 1), (2, 0)] {
        chat.model
            .answers
            .lock()
            .unwrap()
            .push_back(format!("look ![a]({})", path.display()));
        chat.say("show me");
        eventually("asked", || {
            asked() == round && chat.fake.buttons().len() == 2
        })
        .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(uploads(&chat).is_empty());
        // The text before the image did not wait.
        let before = chat.replies();
        assert_eq!(before.iter().filter(|r| r.ends_with("look")).count(), round);
        chat.fake
            .press(OWNER, OWNER, &chat.fake.buttons()[button].1);
        eventually("the answer", || {
            chat.replies()
                .iter()
                .filter(|r| r.ends_with("look"))
                .count()
                == round
        })
        .await;
        if button == 1 {
            chat.reply_containing("a: image could not be sent").await;
            assert!(uploads(&chat).is_empty());
        } else {
            eventually("the photo", || uploads(&chat).len() == 1).await;
        }
        chat.quiet().await;
    }
}

// Unix only: a locked bot's folder limits; Windows refuses its turns.
#[cfg(unix)]
#[tokio::test]
async fn a_personal_bot_shows_only_what_its_folder_limits_allow() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    both.pair(ANNA, &nova).await;
    let folder = both.chat.dir.path().join("folder-Nova");
    std::fs::write(folder.join("mine.png"), PNG).unwrap();
    let theirs = write(&both.chat, "theirs.png", PNG);
    both.chat
        .model
        .answers
        .lock()
        .unwrap()
        .push_back(format!("![mine](mine.png) ![theirs]({theirs})"));
    both.write(ANNA, "show me");
    both.told(ANNA, "theirs: image could not be sent").await;
    assert_eq!(both.to(ANNA)[1..], ["theirs: image could not be sent"]);
    let data = both.pal.data.lock().unwrap();
    assert_eq!(data.uploads.len(), 1);
    assert_eq!(caption(&data.uploads[0].1), "mine");
    assert_eq!(data.log.last().unwrap(), "theirs: image could not be sent");
    // The lock records it like any other refused file.
    let blocked = both.chat.state.db.lock_blocks(&nova.id, 9).unwrap();
    assert!(blocked.iter().any(|b| b.detail.contains("theirs.png")));
}
