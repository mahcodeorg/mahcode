//! Photos, documents, albums and the messages that are not supported.

use std::path::PathBuf;

use super::*;
use crate::telegram::files_in::safe_name;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really";

fn photo(id: &str) -> Value {
    json!([{ "file_id": "small", "file_size": 1 }, { "file_id": id, "file_size": 100 }])
}

/// The saved file named by the last line of `message`.
fn saved_path(message: &str) -> PathBuf {
    PathBuf::from(message.lines().last().unwrap())
}

#[tokio::test]
async fn a_photo_with_caption_is_stored_like_an_app_attachment() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.fake.file_bytes("p1", PNG);
    chat.fake.media(
        OWNER,
        json!({ "photo": photo("p1"), "caption": "/stop looking" }),
    );
    chat.quiet().await;
    let heard = chat.heard(&fox);
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert!(heard[0].starts_with("/stop looking\n\n"), "{}", heard[0]);
    let path = saved_path(&heard[0]);
    assert!(path.is_absolute(), "{}", heard[0]);
    assert_eq!(
        path.parent().unwrap(),
        std::path::absolute(chat.state.transcript_mgr.attachments_dir(&fox.session_id)).unwrap()
    );
    let name = path.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        crate::routes_attachments::attachment_mime(name),
        Some("image/png")
    );
    assert_eq!(std::fs::read(&path).unwrap(), PNG);
    chat.reply_containing("reply</b> 0").await;
}

#[tokio::test]
async fn a_hostile_document_name_is_only_a_name() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.fake.file_bytes("d1", b"#!/bin/sh\necho no\n");
    chat.fake.media(
        OWNER,
        json!({ "document": { "file_id": "d1", "file_name": "../../.ssh/$(rm) x.png" } }),
    );
    chat.quiet().await;
    let heard = chat.heard(&fox);
    let path = saved_path(&heard[0]);
    let dir = std::path::absolute(chat.state.transcript_mgr.attachments_dir(&fox.session_id));
    assert_eq!(path.parent().unwrap(), dir.unwrap());
    let name = path.file_name().unwrap().to_str().unwrap();
    assert!(name.ends_with("-__rm__x.png.bin"), "{name}");
    assert!(heard[0].contains("do not run it"));
    assert!(!heard[0].contains(TOKEN) && !heard[0].contains("127.0.0.1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0);
    }
    assert_eq!(safe_name(".env"), "env");
    assert_eq!(safe_name("a\\..\\b\n.txt"), "b_.txt");
    assert_eq!(safe_name("..."), "file");
    assert!(safe_name(&format!("{}.pdf", "x".repeat(300))).ends_with("x.pdf"));
}

#[tokio::test]
async fn an_album_is_one_message() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    for id in ["a", "b", "c"] {
        chat.fake.file_bytes(id, PNG);
        let mut parts = json!({ "photo": photo(id), "media_group_id": "g" });
        if id == "a" {
            parts["caption"] = "three".into();
        }
        chat.fake.media(OWNER, parts);
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    // Sent afterwards, so it must not overtake the album.
    chat.say("after");
    chat.quiet().await;
    let heard = chat.heard(&fox);
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].starts_with("three\n\n"), "{}", heard[0]);
    assert_eq!(heard[0].lines().filter(|l| l.ends_with(".png")).count(), 3);
    assert_eq!(heard[1], "after");
}

#[tokio::test]
async fn too_large_too_many_and_unsupported_get_an_answer() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.fake.media(
        OWNER,
        json!({ "document": { "file_id": "big", "file_name": "big.zip", "file_size": 30_000_000 } }),
    );
    chat.reply_containing("big.zip is larger than 20 MB").await;
    chat.fake
        .media(OWNER, json!({ "voice": { "file_id": "v" } }));
    chat.reply_containing("transcription is not set up").await;
    chat.fake.media(OWNER, json!({ "sticker": {} }));
    chat.reply_containing("Stickers are not supported").await;
    chat.fake.media(OWNER, json!({ "poll": {} }));
    chat.reply_containing("This kind of message is not supported")
        .await;
    for _ in 0..3 {
        chat.fake
            .media(OWNER, json!({ "video": {}, "media_group_id": "v" }));
    }
    chat.reply_containing("Videos are not supported").await;
    chat.quiet().await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let videos = chat
        .replies()
        .iter()
        .filter(|r| r.contains("Videos"))
        .count();
    assert_eq!(videos, 1);
    assert!(chat.heard(&fox).is_empty());

    for index in 0..10 {
        let id = format!("f{index}");
        chat.fake.file_bytes(&id, b"text");
        chat.fake.media(
            OWNER,
            json!({ "document": { "file_id": id, "file_name": "n.txt" }, "media_group_id": "many" }),
        );
    }
    chat.reply_containing("Only 8 files").await;
    chat.quiet().await;
    let heard = chat.heard(&fox);
    assert_eq!(heard[0].matches("[File from Telegram").count(), 8);
}

#[tokio::test]
async fn another_account_and_failed_downloads_store_nothing() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.fake.file_bytes("x", PNG);
    chat.fake.media(8, json!({ "photo": photo("x") }));
    chat.fake.drained().await;
    assert_eq!(chat.fake.count("getFile"), 0);

    chat.fake.media(OWNER, json!({ "photo": photo("gone") }));
    chat.reply_containing("I could not download photo.jpg")
        .await;
    chat.quiet().await;
    assert!(chat.heard(&fox).is_empty());
    assert!(!chat.replies().iter().any(|r| r.contains(TOKEN)));
}

#[tokio::test]
async fn an_accepted_file_survives_a_crash_and_is_delivered_once() {
    let mut chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.fake.file_bytes("p", PNG);
    chat.handle.stop().await;
    let generation = chat.handle.lock().generation;
    let update: crate::telegram::api::Update = serde_json::from_value(json!({
        "update_id": 1000,
        "message": {
            "message_id": 500,
            "chat": { "id": OWNER, "type": "private" },
            "from": { "id": OWNER, "first_name": "U" },
            "photo": photo("p"),
        }
    }))
    .unwrap();
    chat.handle.intake(generation, timing(), &update).unwrap();
    chat.restart().await;
    chat.quiet().await;
    assert_eq!(chat.heard(&fox).len(), 1);
    assert_eq!(chat.fake.count("getFile"), 1);
}
