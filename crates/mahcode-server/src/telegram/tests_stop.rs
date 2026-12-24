//! `/stop` from the owner.

use super::*;

#[tokio::test]
async fn stop_ends_the_current_bots_turn_and_says_so() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.say("/stop");
    chat.reply_containing("Choose a bot first").await;
    chat.bot_says(&fox, "hi").await;
    chat.say("hello");
    chat.quiet().await;
    chat.say("/stop");
    chat.reply_containing("nothing to stop").await;
    // Stopping nothing leaves no stop latch behind.
    let latch = chat.state.db.stop_latch_source(&fox.session_id).unwrap();
    assert_eq!(latch, None);

    chat.shut_gate();
    chat.say("work");
    eventually("running", || chat.calls() == 2).await;
    chat.fake.press(8, OWNER, "r:x:a");
    chat.fake.message(8, "private", "/stop");
    chat.fake.drained().await;
    assert!(chat.state.db.turn_lock(fox.session_id).try_lock().is_err());

    chat.say("/stop@mahcode_test_bot");
    let told = chat.reply_containing("Stopped my running turn").await;
    assert!(told.starts_with("🦊 <b>Fox</b>\n"), "{told}");
    eventually("stopped", || {
        chat.state.db.turn_lock(fox.session_id).try_lock().is_ok()
    })
    .await;
    chat.quiet().await;
    assert!(chat.fake.count("setMyCommands") >= 1);
}

#[tokio::test]
async fn stop_ends_a_waiting_permission_request() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.ask((
        "shell",
        json!({ "command": "echo hi", "description": "say hi" }),
    ));
    chat.state
        .db
        .set_session_permission_mode(&fox.session_id, Some(mahcode_core::PermissionMode::Ask))
        .unwrap();
    chat.say("go");
    chat.reply_containing("Permission needed").await;
    eventually("buttons", || chat.fake.buttons().len() == 2).await;
    let buttons = chat.fake.buttons();
    chat.say("/stop");
    chat.reply_containing("Stopped my running turn").await;
    chat.edit_containing("No longer needed").await;
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.toast_containing("Already handled").await;
}
