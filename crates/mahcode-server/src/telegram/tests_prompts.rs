//! Questions asked over Telegram, and the races around their buttons.

use super::*;

pub(super) fn question(text: &str, multi: bool) -> (&'static str, Value) {
    (
        "question",
        json!({
            "question": text,
            "options": [
                { "label": "Red <b>", "description": "the warm one", "recommended": true },
                "Blue",
            ],
            "is_multi_select": multi,
        }),
    )
}

impl Chat {
    pub fn ask(&self, call: (&'static str, Value)) {
        self.model.tools.lock().unwrap().push_back(call);
    }

    /// The text the question tool was answered with.
    pub fn answers(&self, bot: &BotRecord) -> Vec<String> {
        let calls = self.state.db.list_tool_calls(&bot.session_id).unwrap();
        calls
            .into_iter()
            .filter(|c| c.tool_name == "question")
            .filter_map(|c| c.result)
            .collect()
    }

    pub fn toasts(&self) -> Vec<String> {
        self.fake.data.lock().unwrap().toasts.clone()
    }

    pub async fn toast_containing(&self, needle: &str) {
        eventually(needle, || self.toasts().iter().any(|t| t.contains(needle))).await;
    }

    /// Texts of the message edits.
    pub fn edits(&self) -> Vec<String> {
        let data = self.fake.data.lock().unwrap();
        data.edits
            .iter()
            .filter_map(|e| e["text"].as_str().map(str::to_string))
            .collect()
    }

    pub async fn edit_containing(&self, needle: &str) -> String {
        eventually(needle, || self.edits().iter().any(|e| e.contains(needle))).await;
        self.edits()
            .into_iter()
            .find(|e| e.contains(needle))
            .unwrap()
    }

    pub async fn buttons_after(&self, needle: &str) -> Vec<(String, String)> {
        self.reply_containing(needle).await;
        eventually("buttons", || !self.fake.buttons().is_empty()).await;
        self.fake.buttons()
    }

    /// Ask a question from a Telegram turn and return its buttons.
    pub async fn asked(&self, bot: &BotRecord, multi: bool) -> Vec<(String, String)> {
        self.bot_says(bot, "hi").await;
        self.ask(question("Which colour?", multi));
        self.say("go");
        let buttons = self.buttons_after("Which colour?").await;
        eventually("asked", || {
            self.state
                .db
                .get_session(&bot.session_id)
                .unwrap()
                .unwrap()
                .status
                != SessionStatus::Running
        })
        .await;
        buttons
    }

    pub async fn restart(&mut self) {
        self.handle.stop().await;
        self.handle = handle_at(self.dir.path(), &self.fake.url, timing());
        self.handle.attach(self.state.clone());
        self.handle.start_if_enabled();
    }

    /// Answer the pending question the way the app does.
    pub async fn answer_in_app(&self, bot: &BotRecord, answer: &str) {
        let record = self
            .state
            .db
            .pending_question_call(&bot.session_id)
            .unwrap()
            .expect("a pending question");
        let SystemEvent::QuestionRequested {
            message_id,
            call_id,
            ..
        } = crate::dispatch::event_from_pending_question(bot.session_id, record).unwrap()
        else {
            panic!("not a question");
        };
        crate::dispatch::dispatch_answer_question(
            self.state.clone(),
            bot.session_id,
            message_id,
            call_id,
            answer.into(),
        )
        .await;
    }
}

#[tokio::test]
async fn a_button_answers_the_question_once_and_the_reply_comes_back() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, false).await;
    let sent = chat.reply_containing("Which colour?").await;
    assert!(sent.starts_with("🦊 <b>Fox</b>\n❓"), "{sent}");
    assert!(
        sent.contains("1. Red &lt;b&gt; (recommended) — the warm one"),
        "{sent}"
    );
    assert_eq!(buttons.len(), 2);
    for (_, data) in &buttons {
        assert!(data.len() <= 64 && data.starts_with("r:"), "{data}");
        assert!(!data.contains(&fox.session_id.to_string()), "{data}");
    }

    // Another account presses: nothing at all happens.
    chat.fake.press(8, OWNER, &buttons[1].1);
    chat.fake.press(8, 8, &buttons[1].1);
    chat.fake.drained().await;
    assert!(chat.toasts().is_empty());

    chat.fake.press(OWNER, OWNER, &buttons[1].1);
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.reply_containing("reply</b> 1").await;
    chat.edit_containing("<b>Answered</b>").await;
    assert_eq!(chat.answers(&fox), ["Selected options:\n- Blue"]);
    chat.toast_containing("Already handled").await;
    chat.quiet().await;
    // Pressed again later: still nothing.
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.fake.drained().await;
    assert_eq!(chat.calls(), 2);
    assert_eq!(
        chat.replies().iter().filter(|r| r.contains("❓")).count(),
        1
    );
}

#[tokio::test]
async fn typing_or_replying_answers_a_waiting_question() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.asked(&fox, false).await;
    chat.say("green, actually");
    chat.reply_containing("reply</b> 1").await;
    assert_eq!(chat.answers(&fox), ["Free-text answer:\ngreen, actually"]);
    assert_eq!(chat.heard(&fox), ["go"]);
    chat.edit_containing("<b>Answered</b>").await;
    chat.quiet().await;

    // A reply to the answered question sends nothing.
    let old = chat.id_of("Which colour?");
    chat.fake
        .text(OWNER, "private", "too late", Some((old, "x")));
    chat.reply_containing("no longer open").await;
    assert_eq!(chat.heard(&fox), ["go"]);

    chat.ask(question("And size?", false));
    chat.say("next");
    chat.buttons_after("And size?").await;
    let asked = chat.id_of("And size?");
    chat.fake.text(OWNER, "private", "huge", Some((asked, "x")));
    chat.reply_containing("reply</b> 3").await;
    assert_eq!(chat.answers(&fox)[1], "Free-text answer:\nhuge");
}

#[tokio::test]
async fn multiple_choices_are_toggled_then_done() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, true).await;
    assert_eq!(buttons.len(), 3);
    assert_eq!(buttons[0].0, "☐ Red <b>");
    chat.fake.press(OWNER, OWNER, &buttons[2].1);
    chat.toast_containing("Choose at least one").await;
    for button in [0, 1, 0, 0] {
        chat.fake.press(OWNER, OWNER, &buttons[button].1);
    }
    eventually("redrawn", || chat.fake.count("editMessageReplyMarkup") >= 4).await;
    chat.fake.press(OWNER, OWNER, &buttons[2].1);
    chat.reply_containing("reply</b> 1").await;
    assert_eq!(chat.answers(&fox), ["Selected options:\n- Red <b>\n- Blue"]);
}

#[tokio::test]
async fn answered_in_the_app_the_buttons_go_and_do_nothing() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, false).await;
    chat.answer_in_app(&fox, "from the app").await;
    chat.edit_containing("Answered in mahcode").await;
    // The turn came from Telegram, so its answer still arrives.
    chat.reply_containing("reply</b> 1").await;
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.toast_containing("Already handled").await;
    assert_eq!(chat.answers(&fox), ["from the app"]);
}

#[tokio::test]
async fn app_and_telegram_answering_at_once_apply_one_answer() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, false).await;
    let lock = chat.state.db.turn_lock(fox.session_id);
    let guard = lock.lock().await;
    chat.fake.press(OWNER, OWNER, &buttons[1].1);
    chat.fake.drained().await;
    let app = chat.answer_in_app(&fox, "from the app");
    let release = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(guard);
    };
    tokio::join!(app, release);
    eventually("closed", || !chat.edits().is_empty()).await;
    chat.quiet().await;
    assert_eq!(chat.answers(&fox).len(), 1);
    assert_eq!(chat.calls(), 2);
}

#[tokio::test]
async fn an_open_question_survives_a_restart_and_is_not_sent_again() {
    let mut chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, false).await;
    chat.restart().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        chat.replies().iter().filter(|r| r.contains("❓")).count(),
        1
    );
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.reply_containing("reply</b> 1").await;
    assert_eq!(chat.answers(&fox), ["Selected options:\n- Red <b>"]);
}

#[tokio::test]
async fn an_answer_saved_before_a_crash_is_applied_once() {
    let mut chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let buttons = chat.asked(&fox, false).await;
    chat.handle.stop().await;
    let generation = chat.handle.lock().generation;
    let update: super::super::api::Update = serde_json::from_value(json!({
        "update_id": 1000,
        "callback_query": {
            "id": "cb",
            "from": { "id": OWNER, "first_name": "U" },
            "message": { "message_id": 3, "chat": { "id": OWNER, "type": "private" } },
            "data": buttons[1].1,
        }
    }))
    .unwrap();
    let actions = chat.handle.intake(generation, timing(), &update).unwrap();
    assert_eq!(actions.len(), 1);
    assert!(chat.answers(&fox).is_empty());
    chat.restart().await;
    chat.reply_containing("reply</b> 1").await;
    assert_eq!(chat.answers(&fox), ["Selected options:\n- Blue"]);
}

#[tokio::test]
async fn app_turns_ask_only_bots_that_report_important_events() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let ask = |chat: &Chat, bot: &BotRecord| {
        chat.ask(question("From the app?", false));
        crate::dispatch::dispatch_turn(chat.state.clone(), bot.session_id, "app".into(), None)
    };
    ask(&chat, &fox).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(chat.replies().is_empty(), "{:?}", chat.replies());

    let owl = chat.bot("Owl");
    chat.switch(&owl, true, true);
    ask(&chat, &owl).await;
    let buttons = chat.buttons_after("From the app?").await;
    assert!(chat.replies()[0].starts_with("🦊 <b>Owl</b>"));
    // Answered from Telegram, so its outcome comes back too.
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.reply_containing("reply</b>").await;
}

#[tokio::test]
async fn switching_off_or_unlinking_ends_the_buttons() {
    for case in ["bot", "integration", "unlink", "deleted"] {
        let chat = Chat::start().await;
        let fox = chat.bot("Fox");
        let buttons = chat.asked(&fox, false).await;
        match case {
            "bot" => chat.switch(&fox, false, false),
            "integration" => chat.handle.set_enabled(false).await.unwrap(),
            "unlink" => chat.handle.unlink(OWNER).unwrap(),
            _ => {
                chat.state.db.delete_bot(&fox.id).unwrap();
            }
        }
        chat.edit_containing("No longer needed").await;
        chat.fake.press(OWNER, OWNER, &buttons[0].1);
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(chat.answers(&fox).is_empty(), "{case}");
        assert_eq!(chat.calls(), 1, "{case}");
    }
}
