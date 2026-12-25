//! Chatting with a personal bot, and who hears what.

use super::*;
use crate::db::automations::AutomationRecord;

fn text_call(text: &str) -> serde_json::Map<String, Value> {
    json!({ "text": text }).as_object().unwrap().clone()
}

/// Both Telegram bots, two personal bots with a person each, and a Project
/// Bot whose owner is linked to the system bot and paired to nothing.
async fn crowd() -> (Both, BotRecord, BotRecord, BotRecord) {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let iris = both.bot("Iris");
    let fox = both.chat.bot("Fox");
    both.pair(ANNA, &nova).await;
    both.pair(BEN, &iris).await;
    (both, nova, iris, fox)
}

#[tokio::test]
async fn a_bot_is_only_ever_heard_by_its_own_person() {
    let (both, nova, iris, fox) = crowd().await;
    let system_before = both.chat.replies().len();
    let system = &both.chat.handle;
    let personal = both.personal();

    personal.send_as_bot(&nova, None, "from nova").await.unwrap();
    personal.send_as_bot(&iris, None, "from iris").await.unwrap();
    system.send_as_bot(&fox, None, "from fox").await.unwrap();
    // Each handle refuses the other kind, and nobody else's chat.
    assert!(system.send_as_bot(&nova, None, "leak").await.is_err());
    assert!(system.send_as_bot(&nova, Some(OWNER), "leak").await.is_err());
    assert!(personal.send_as_bot(&fox, None, "leak").await.is_err());
    assert!(personal.send_as_bot(&nova, Some(BEN), "leak").await.is_err());
    assert!(personal.send_as_bot(&nova, Some(OWNER), "leak").await.is_err());
    // The same through the tool, for every bot.
    for (bot, text) in [(&nova, "tool nova"), (&iris, "tool iris"), (&fox, "tool fox")] {
        let args = text_call(text);
        tool::call(&both.chat.state, &args, Some(bot.session_id))
            .await
            .unwrap();
    }
    both.settle().await;

    // No header: there is one bot in the chat.
    assert_eq!(both.to(ANNA)[1..], ["from nova", "tool nova"]);
    assert_eq!(both.to(BEN)[1..], ["from iris", "tool iris"]);
    assert!(both.to(OWNER).is_empty());
    let system_sent = both.chat.fake.sent();
    assert!(system_sent.iter().all(|(chat, _)| *chat == OWNER));
    let new: Vec<String> = both.chat.replies()[system_before..].to_vec();
    assert_eq!(new.len(), 2);
    assert!(new.iter().all(|t| t.contains("<b>Fox</b>")), "{new:?}");
}

#[tokio::test]
async fn a_person_reaches_only_their_bot_and_only_on_its_telegram_bot() {
    let (both, nova, iris, fox) = crowd().await;
    // The paired people are strangers to the system bot, and the linked owner
    // to the personal one.
    both.chat.fake.message(ANNA, "private", "to the system bot");
    both.write(OWNER, "to the personal bot");
    both.pal.message(ANNA, "group", "from a group");
    both.settle().await;
    assert_eq!(both.chat.calls(), 0);

    both.write(ANNA, "hi nova");
    both.told(ANNA, "reply").await;
    assert_eq!(both.chat.heard(&nova), ["hi nova"]);
    assert!(both.chat.heard(&iris).is_empty());
    assert!(both.chat.heard(&fox).is_empty());
    assert_eq!(both.to(ANNA)[1], "<b>reply</b> 0");
    assert_eq!(both.to(BEN).len(), 1);
    assert!(both.to(OWNER).is_empty());
    let message = &both.chat.state.db.list_messages(&nova.session_id).unwrap()[0];
    let via = both.chat.state.db.get_message_via(message.id).unwrap();
    assert_eq!(via.as_deref(), Some("telegram"));

    // Commands: no list of bots.
    both.write(ANNA, "/bots");
    both.write(ANNA, "/help");
    both.write(ANNA, "/stop");
    both.told(ANNA, "Nothing is running").await;
    both.told(ANNA, "personal assistant").await;
    assert!(both.pal.buttons().is_empty());
    assert!(!both.to(ANNA).iter().any(|t| t.contains("Choose") || t.contains("Iris")));
}

#[tokio::test]
async fn what_the_owner_types_in_the_app_stays_in_the_app() {
    let (both, nova, _, _) = crowd().await;
    let before = answers(&both.chat, &nova);
    crate::mcp_send_message::deliver_auto_as(
        &both.chat.state,
        nova.session_id,
        MessageId::new(),
        "typed by the owner".into(),
    )
    .await
    .unwrap();
    eventually("app turn answered", || answers(&both.chat, &nova) > before).await;
    both.settle().await;
    assert_eq!(both.to(ANNA).len(), 1, "{:?}", both.to(ANNA));
}

#[tokio::test]
async fn unpairing_ends_access_at_once() {
    let (both, nova, _, _) = crowd().await;
    both.chat.shut_gate();
    both.write(ANNA, "slow one");
    eventually("turn running", || both.chat.calls() == 1).await;
    both.personal().unpair(&nova.id).unwrap();
    both.chat.open_gate();
    both.write(ANNA, "am I still in?");
    both.settle().await;
    assert_eq!(both.to(ANNA).len(), 1, "{:?}", both.to(ANNA));
    assert_eq!(both.chat.calls(), 1);
    assert!(
        both.personal()
            .send_as_bot(&nova, None, "leak")
            .await
            .is_err()
    );
    assert!(!tool::listed_for(&both.chat.state, Some(nova.session_id)));
    // The same account can be invited again.
    both.pair(ANNA, &nova).await;
}

#[tokio::test]
async fn a_deleted_bot_keeps_no_person_and_no_invitation() {
    let (both, nova, _, _) = crowd().await;
    let lone = both.bot("Lone");
    let code = both.invite(&lone);
    both.personal().forget_bot(&nova.id);
    both.personal().forget_bot(&lone.id);
    both.write(ANNA, "hello?");
    both.write(13, &format!("/start {code}"));
    both.told(13, "not valid").await;
    both.settle().await;
    assert_eq!(both.chat.calls(), 0);
    assert!(both.view(&nova)["paired"].is_null());
}

#[tokio::test]
async fn questions_come_with_buttons_and_no_header() {
    let (both, _, _, _) = crowd().await;
    both.chat.model.tools.lock().unwrap().push_back((
        "question",
        json!({ "question": "Tea or coffee?", "options": [
            { "label": "Tea", "description": "" }, { "label": "Coffee", "description": "" }
        ] }),
    ));
    both.write(ANNA, "ask me");
    let asked = both.told(ANNA, "Tea or coffee").await;
    assert!(asked.starts_with('❓'), "{asked}");
    let buttons = both.pal.buttons();
    // Someone else's press does nothing.
    both.pal.press(BEN, BEN, &buttons[0].1);
    both.pal.press(ANNA, ANNA, &buttons[1].1);
    both.told(ANNA, "reply").await;
    assert!(!both.to(BEN).iter().any(|t| t.contains("Tea")));
    assert!(both.chat.fake.sent().iter().all(|(_, t)| !t.contains("Tea")));
}

#[tokio::test]
async fn a_scheduled_run_is_answered_to_the_paired_person() {
    let (both, nova, _, _) = crowd().await;
    let now = Utc::now();
    let automation = AutomationRecord {
        id: "a1".into(),
        name: "water".into(),
        project_id: nova.project_id.clone(),
        prompt: "remind me to drink water".into(),
        schedule_json: "{}".into(),
        enabled: true,
        model: None,
        agent: None,
        session_ttl_seconds: None,
        overlap: "skip".into(),
        catch_up: "skip".into(),
        target_bot_id: Some(nova.id.clone()),
        next_run_at: None,
        created_at: now,
        updated_at: now,
    };
    both.chat.state.db.insert_automation(&automation).unwrap();
    crate::automation_runner::start_run(&both.chat.state, &automation, "manual", now, now).unwrap();
    both.told(ANNA, "reply").await;
    both.settle().await;
    assert_eq!(both.to(ANNA).len(), 2);
    assert_eq!(both.to(BEN).len(), 1);
    assert!(both.chat.replies().is_empty(), "{:?}", both.chat.replies());
}

#[tokio::test]
async fn an_unsent_scheduled_run_is_not_delivered_again_after_a_restart() {
    let (both, nova, _, _) = crowd().await;
    TelegramHandle::await_scheduled(&both.chat.state, &nova, MessageId::new());
    both.chat.handle.stop();
    let again = handle_at(both.chat.dir.path(), &both.chat.fake.url, timing());
    again.attach(both.chat.state.clone());
    again.start_if_enabled();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(both.chat.calls(), 0);
    assert!(both.chat.heard(&nova).is_empty());
}

#[tokio::test]
async fn the_tool_and_the_charter_line_follow_the_pairing() {
    let both = Both::start().await;
    let nova = both.bot("Nova");
    let fox = both.chat.bot("Fox");
    let charter = |bot: &BotRecord| {
        let context = crate::engine_prompt::bot_prompt_context(&both.chat.state, bot.session_id);
        crate::engine_prompt::format_bot_prompt_note(&context.unwrap(), bot.session_id)
    };
    let unpaired = charter(&nova);
    let project = charter(&fox);
    assert!(!unpaired.contains("Telegram"));
    assert!(!tool::listed_for(&both.chat.state, Some(nova.session_id)));

    both.pair(ANNA, &nova).await;
    assert!(tool::listed_for(&both.chat.state, Some(nova.session_id)));
    let paired = charter(&nova);
    let line = format!("{}\n", crate::personal::prompt::TELEGRAM_LINE);
    assert_eq!(paired.replace(&line, ""), unpaired);
    assert!(paired.contains(&line));
    assert_eq!(charter(&fox), project);

    // A turn offers the tool, and the switches still hold.
    both.write(ANNA, "hi");
    both.told(ANNA, "reply").await;
    let offered = both.chat.model.offered.lock().unwrap().clone();
    assert!(offered.contains(&tool::native_name()), "{offered:?}");
    assert!(!offered.iter().any(|t| t == "shell"));
}

#[tokio::test]
async fn files_go_both_ways_and_only_from_where_the_bot_may() {
    let (both, nova, _, _) = crowd().await;
    both.pal.file_bytes("doc", b"from anna");
    both.pal.media(
        ANNA,
        json!({ "document": { "file_id": "doc", "file_name": "note.txt" }, "caption": "look" }),
    );
    both.told(ANNA, "reply").await;
    let heard = both.chat.heard(&nova);
    let saved = heard[0].lines().last().unwrap().to_string();
    assert_eq!(std::fs::read(&saved).unwrap(), b"from anna");

    let own = both.chat.dir.path().join("folder-Nova/out.txt");
    // Outside the data directory, like a real "elsewhere".
    let outside = tempfile::TempDir::new().unwrap();
    let others = outside.path().join("private.txt");
    let secret = both.chat.dir.path().join("telegram-personal/state.json");
    std::fs::write(&own, "mine").unwrap();
    std::fs::write(&others, "not mine").unwrap();
    let send = |path: String| {
        let args = json!({ "files": [path] }).as_object().unwrap().clone();
        let state = both.chat.state.clone();
        let session = nova.session_id;
        async move { tool::call(&state, &args, Some(session)).await }
    };
    send("out.txt".into()).await.unwrap();
    send(saved).await.unwrap();
    for path in [&others, &secret] {
        let refused = send(path.to_string_lossy().into_owned()).await.unwrap_err();
        assert!(refused.contains("cannot send"), "{refused}");
    }
    assert_eq!(both.pal.data.lock().unwrap().uploads.len(), 2);
    assert!(both.chat.fake.data.lock().unwrap().uploads.is_empty());
    // Neither a link inside the folder nor `..` leads out of it.
    let link = both.chat.dir.path().join("folder-Nova/link.txt");
    std::os::unix::fs::symlink(&others, link).unwrap();
    assert!(send("link.txt".into()).await.is_err());
    assert!(send("../telegram-personal/state.json".into()).await.is_err());
    assert!(!both.chat.state.db.lock_blocks(&nova.id, 9).unwrap().is_empty());

    // With the switch, files elsewhere too, but never the Telegram files.
    let mut open = BotPermissions::new_bot();
    open.files_elsewhere = true;
    let patch = crate::db_bots::BotPatch {
        permissions: Some(open),
        ..Default::default()
    };
    both.chat.state.db.update_bot(&nova.id, &patch).unwrap();
    send(others.to_string_lossy().into_owned()).await.unwrap();
    assert!(send(secret.to_string_lossy().into_owned()).await.is_err());
}

#[tokio::test]
async fn refused_attempts_reach_the_owner_once_and_only_on_the_system_bot() {
    let (both, nova, _, _) = crowd().await;
    let log = crate::personal::lock::blocks::BlockLog::new(&both.chat.state, &nova.id);
    log.record("read", "/etc/shadow");
    log.record("read", "/etc/shadow");
    log.record("web_fetch", "http://127.0.0.1/");
    both.settle().await;
    let told: Vec<String> = both
        .chat
        .fake
        .sent()
        .into_iter()
        .filter(|(chat, text)| *chat == OWNER && text.contains("refused"))
        .map(|(_, text)| text)
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Nova") && told[0].contains("/etc/shadow"), "{told:?}");
    // The person chatting with the bot hears nothing of it.
    assert!(both.to(ANNA).iter().all(|text| !text.contains("refused")));
    assert_eq!(both.chat.state.db.lock_blocks(&nova.id, 9).unwrap().len(), 3);
}
