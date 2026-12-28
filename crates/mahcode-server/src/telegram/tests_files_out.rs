//! Files a bot sends: what passes, what is refused, approval.

use std::path::Path;

use mahcode_core::PermissionMode;

use super::*;
use crate::telegram::tool;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really";

async fn send(chat: &Chat, bot: &BotRecord, args: Value) -> Result<Value, String> {
    tool::call(&chat.state, args.as_object().unwrap(), Some(bot.session_id)).await
}

/// A file of the project, which is the test directory.
fn write(chat: &Chat, name: &str, bytes: &[u8]) -> String {
    let path = chat.dir.path().join("proj").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

fn uploads(chat: &Chat) -> Vec<(String, String)> {
    chat.fake.data.lock().unwrap().uploads.clone()
}

#[tokio::test]
async fn images_go_as_photos_and_the_rest_as_documents_with_the_header() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    write(&chat, "shot.png", PNG);
    let report = write(&chat, "out/report.txt", b"all good");
    let result = send(
        &chat,
        &fox,
        json!({ "text": "here", "files": ["shot.png", report] }),
    )
    .await
    .unwrap();
    assert_eq!(result["files"], 2);
    let sent = uploads(&chat);
    assert_eq!(sent[0].0, "sendPhoto");
    assert!(sent[0].1.contains("filename=\"shot.png\""));
    assert_eq!(sent[1].0, "sendDocument");
    assert!(sent[1].1.contains("🦊 <b>Fox</b>") && sent[1].1.contains("all good"));
    assert!(chat.replies()[0].contains("here"));

    // Files alone need no text; a refused photo is sent as a document.
    chat.fake.once(
        "sendPhoto",
        error(400, "Bad Request: PHOTO_INVALID_DIMENSIONS"),
    );
    send(&chat, &fox, json!({ "files": ["shot.png"] }))
        .await
        .unwrap();
    assert_eq!(uploads(&chat)[2].0, "sendDocument");
}

#[tokio::test]
async fn secrets_escapes_and_links_are_refused_and_nothing_is_sent() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let outside = TempDir::new().unwrap();
    std::fs::write(outside.path().join("o.txt"), "outside").unwrap();
    let root = chat.dir.path().join("proj");
    let link =
        |target: &Path, name: &str| crate::test_platform::symlink(target, root.join(name)).unwrap();

    write(&chat, "ok.txt", b"fine");
    write(&chat, ".env", b"A=1");
    write(&chat, ".env.local", b"A=1");
    write(&chat, "server.pem", b"x");
    write(&chat, "id_ed25519", b"x");
    write(&chat, "data.db", b"x");
    write(&chat, ".ssh/config", b"x");
    write(&chat, ".config/mahcode/config.toml", b"x");
    write(&chat, "notes.txt", b"-----BEGIN OPENSSH PRIVATE KEY-----\n");
    write(&chat, "dump.bin", b"SQLite format 3\0....");
    write(&chat, "copied.txt", format!("t={TOKEN}").as_bytes());
    write(&chat, "hard.txt", b"x");
    std::fs::hard_link(root.join("hard.txt"), root.join("hard2.txt")).unwrap();
    link(&outside.path().join("o.txt"), "escape.txt");
    link(outside.path(), "escapedir");
    link(&root.join(".env"), "innocent.txt");
    link(&root.join("ok.txt"), ".env.link");

    // The daemon's own files, reached directly and through a link.
    let token = chat.dir.path().join("telegram").join("token");
    assert!(token.exists(), "{token:?}");
    link(&token, "t.txt");

    let outside_file = outside.path().join("o.txt").to_string_lossy().into_owned();
    for bad in [
        ".env",
        ".env.local",
        "server.pem",
        "id_ed25519",
        "data.db",
        ".ssh/config",
        ".config/mahcode/config.toml",
        "notes.txt",
        "dump.bin",
        "copied.txt",
        "hard.txt",
        "escape.txt",
        "escapedir/o.txt",
        "innocent.txt",
        ".env.link",
        "t.txt",
        "../telegram/token",
        "../telegram/chat.json",
        "../x",
        "/etc/passwd",
        &outside_file,
        ".",
        "missing",
    ] {
        let failed = send(&chat, &fox, json!({ "files": ["ok.txt", bad] }))
            .await
            .expect_err(bad);
        assert!(failed.contains("cannot send"), "{bad}: {failed}");
        assert!(!failed.contains(TOKEN), "{failed}");
    }
    assert!(uploads(&chat).is_empty());
    assert!(
        send(&chat, &fox, json!({ "files": "ok.txt" }))
            .await
            .is_err()
    );
    assert!(
        send(&chat, &fox, json!({ "files": vec!["ok.txt"; 11] }))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_project_around_the_data_directory_does_not_open_it() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    // The data directory is the project directory here: nothing in it that
    // another root does not open may leave, except attachments.
    let attachments = chat.state.transcript_mgr.attachments_dir(&fox.session_id);
    std::fs::create_dir_all(&attachments).unwrap();
    std::fs::write(attachments.join("a.txt"), "attached").unwrap();
    std::fs::write(chat.dir.path().join("history.jsonl"), "history").unwrap();
    // A bot working in the data directory itself.
    chat.state
        .db
        .update_session_working_dir(&fox.session_id, Some(&chat.dir.path().to_string_lossy()))
        .unwrap();
    let a = attachments.join("a.txt").to_string_lossy().into_owned();
    send(&chat, &fox, json!({ "files": [a] })).await.unwrap();
    let refused = send(&chat, &fox, json!({ "files": ["history.jsonl"] }))
        .await
        .unwrap_err();
    assert!(refused.contains("private data"), "{refused}");
}

#[tokio::test]
async fn project_bot_cannot_send_another_sessions_attachment() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let other_session = mahcode_core::SessionId::new();
    let own_dir = chat.state.transcript_mgr.attachments_dir(&fox.session_id);
    let other_dir = chat.state.transcript_mgr.attachments_dir(&other_session);
    std::fs::create_dir_all(&own_dir).unwrap();
    std::fs::create_dir_all(&other_dir).unwrap();
    let own_file = own_dir.join("own.txt");
    let other_file = other_dir.join("secret.txt");
    std::fs::write(&own_file, "mine").unwrap();
    std::fs::write(&other_file, "someone else's").unwrap();

    send(
        &chat,
        &fox,
        json!({ "files": [own_file.to_string_lossy().into_owned()] }),
    )
    .await
    .unwrap();
    assert_eq!(uploads(&chat).len(), 1);

    let refused = send(
        &chat,
        &fox,
        json!({ "files": [other_file.to_string_lossy().into_owned()] }),
    )
    .await
    .unwrap_err();
    assert!(refused.contains("outside"), "{refused}");
    assert_eq!(uploads(&chat).len(), 1);
}

#[tokio::test]
async fn ask_mode_asks_first_and_deny_sends_nothing() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.switch(&fox, true, true);
    chat.state
        .db
        .set_session_permission_mode(&fox.session_id, Some(PermissionMode::Ask))
        .unwrap();
    write(&chat, "a.txt", b"a");
    for (button, sent) in [(1, 0), (0, 1)] {
        let call = send(&chat, &fox, json!({ "files": ["a.txt"] }));
        let press = async {
            eventually("asked", || {
                let replies = chat.replies();
                replies
                    .iter()
                    .filter(|r| r.contains("Permission needed"))
                    .count()
                    == sent + 1
                    && chat.fake.buttons().len() == 2
            })
            .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(uploads(&chat).is_empty());
            chat.fake
                .press(OWNER, OWNER, &chat.fake.buttons()[button].1);
        };
        let (result, ()) = tokio::join!(call, press);
        assert_eq!(result.is_ok(), sent == 1, "{result:?}");
        assert_eq!(uploads(&chat).len(), sent);
    }
    let asked = chat.reply_containing("Permission needed").await;
    assert!(
        asked.contains("Send to Telegram:") && asked.contains("a.txt"),
        "{asked}"
    );
}
