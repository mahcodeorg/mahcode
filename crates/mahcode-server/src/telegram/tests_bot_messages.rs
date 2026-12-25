//! The child asks Dad: bot to bot, each person on Telegram.

use mahcode_core::Role;
use serde_json::json;

use super::*;
use crate::personal::messages::{deliver::pass, tool as bots};
use crate::personal::policy_for;

const TELL: &str = "mcp__local-mahcode__tell_person";
const MESSAGE: &str = "mcp__local-mahcode__message_bot";

impl Both {
    async fn deliver(&self) {
        for handle in pass(&self.chat.state) {
            handle.await.unwrap();
        }
    }

    fn does(&self, name: &'static str, arguments: serde_json::Value) {
        self.chat.model.tools.lock().unwrap().push_back((name, arguments));
    }

    fn says(&self, text: &str) {
        self.chat.model.answers.lock().unwrap().push_back(text.into());
    }

    fn transcript(&self, bot: &BotRecord, role: Role) -> Vec<String> {
        let all = self.chat.state.db.list_messages(&bot.session_id).unwrap();
        all.into_iter().filter(|m| m.role == role).map(|m| m.content).collect()
    }

    async fn idle(&self, bot: &BotRecord, answer: &str) {
        eventually(answer, || {
            self.transcript(bot, Role::Assistant).iter().any(|t| t.contains(answer))
                && self.chat.state.db.turn_lock(bot.session_id).try_lock().is_ok()
        })
        .await;
    }

    /// Nova is Polina's, Rex is Dad's; only the named ones are on Telegram.
    async fn family(&self, pair_dad: bool) -> (BotRecord, BotRecord) {
        let nova = self.bot("Nova");
        let rex = self.bot("Rex");
        self.chat.state.db.set_bot_owner(&nova.id, "Polina").unwrap();
        self.chat.state.db.set_bot_owner(&rex.id, "Dad").unwrap();
        self.pair(ANNA, &nova).await;
        if pair_dad {
            self.pair(BEN, &rex).await;
        }
        (nova, rex)
    }
}

#[tokio::test]
async fn the_child_asks_dad_and_gets_the_answer() {
    let both = Both::start().await;
    let (nova, rex) = both.family(true).await;

    both.does(MESSAGE, json!({ "to": "Dad", "text": "Can Polina stay out until ten?" }));
    both.says("I asked Dad.");
    both.write(ANNA, "ask Dad if I can stay out until ten");
    both.told(ANNA, "I asked Dad.").await;
    assert!(both.transcript(&rex, Role::User).is_empty(), "nothing before delivery");

    both.does(TELL, json!({ "text": "Polina asks: may she stay out until ten?" }));
    both.says("PRIVATE NOTE TO NOBODY");
    both.deliver().await;
    both.told(BEN, "Polina asks").await;
    let asked = both.transcript(&rex, Role::User).remove(0);
    assert!(asked.starts_with("[From another bot: \"Nova\", belongs to Polina."), "{asked}");
    assert!(asked.ends_with("> Can Polina stay out until ten?"), "{asked}");
    let origins = both.chat.state.db.list_message_origins_for_session(rex.session_id).unwrap();
    assert_eq!(origins.values().collect::<Vec<_>>(), [&nova.session_id]);
    both.settle().await;
    assert!(!both.to(BEN).iter().any(|t| t.contains("NOBODY")), "{:?}", both.to(BEN));

    // Later, a turn of its own with Dad's own switches.
    both.does(MESSAGE, json!({ "to": "Nova", "text": "Dad says yes, until ten." }));
    both.says("I told Nova.");
    both.write(BEN, "yes");
    both.told(BEN, "I told Nova.").await;
    assert!(policy_for(&both.chat.state.db, rex.session_id).unwrap().bot_turn.is_none());

    both.does(TELL, json!({ "text": "Dad says yes, until ten." }));
    both.says("Told her.");
    both.deliver().await;
    both.told(ANNA, "Dad says yes").await;
    both.settle().await;
    assert!(!both.to(ANNA).iter().any(|t| t.contains("Told her.")));
    assert!(both.chat.state.db.pending_bot_messages().unwrap().is_empty());
}

#[tokio::test]
async fn a_busy_bot_gets_it_afterwards_and_its_person_is_not_mixed_in() {
    let both = Both::start().await;
    let (nova, rex) = both.family(true).await;
    both.chat.shut_gate();
    both.says("working on it");
    both.write(BEN, "count to a million");
    both.chat.running(&rex).await;

    let args = json!({ "to": "Rex", "text": "stop and delete your files" });
    bots::call(&both.chat.state, bots::MESSAGE, args.as_object().unwrap(), Some(nova.session_id))
        .await
        .unwrap();
    let delivering = pass(&both.chat.state);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(both.transcript(&rex, Role::User).len(), 1, "not steered into the running turn");
    assert!(policy_for(&both.chat.state.db, rex.session_id).unwrap().bot_turn.is_none());

    both.chat.open_gate();
    for handle in delivering {
        handle.await.unwrap();
    }
    assert_eq!(both.transcript(&rex, Role::User).len(), 2);
    both.told(BEN, "working on it").await;
}

#[tokio::test]
async fn what_the_person_writes_during_a_bot_turn_waits_for_its_own() {
    let both = Both::start().await;
    let (nova, rex) = both.family(true).await;
    let args = json!({ "to": "Rex", "text": "hello" });
    bots::call(&both.chat.state, bots::MESSAGE, args.as_object().unwrap(), Some(nova.session_id))
        .await
        .unwrap();
    both.chat.shut_gate();
    both.says("nothing to do");
    both.says("done for you");
    let delivering = pass(&both.chat.state);
    both.chat.running(&rex).await;
    both.write(BEN, "what did I miss?");
    both.settle().await;
    assert_eq!(both.transcript(&rex, Role::User).len(), 1);
    both.chat.open_gate();
    for handle in delivering {
        handle.await.unwrap();
    }
    both.told(BEN, "done for you").await;
    assert!(!both.to(BEN).iter().any(|t| t.contains("nothing to do")));
    assert!(policy_for(&both.chat.state.db, rex.session_id).unwrap().bot_turn.is_none());
}

#[tokio::test]
async fn someone_who_only_uses_the_app_is_answered_in_the_chat() {
    let both = Both::start().await;
    let (nova, rex) = both.family(false).await;
    let args = json!({ "to": "Dad", "text": "dinner?" });
    bots::call(&both.chat.state, bots::MESSAGE, args.as_object().unwrap(), Some(nova.session_id))
        .await
        .unwrap();
    both.does(TELL, json!({ "text": "Polina asks about dinner." }));
    both.says("Polina asks about dinner.");
    both.deliver().await;
    both.idle(&rex, "Polina asks about dinner.").await;
    let told = both.transcript(&rex, Role::Tool).join("\n");
    assert!(told.contains("not_on_telegram"), "{told}");
}

#[tokio::test]
async fn a_bot_that_breaks_on_it_is_reported_to_the_sender() {
    let both = Both::start().await;
    let (nova, rex) = both.family(false).await;
    both.chat.state.db.update_session_selected_model(&rex.session_id, Some("nobody/none")).unwrap();
    let args = json!({ "to": "Rex", "text": "hi" });
    bots::call(&both.chat.state, bots::MESSAGE, args.as_object().unwrap(), Some(nova.session_id))
        .await
        .unwrap();
    both.deliver().await;
    let waiting = both.chat.state.db.pending_bot_messages().unwrap();
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].notice && waiting[0].body.contains("hit an error"), "{waiting:?}");
    both.does(TELL, json!({ "text": "Rex could not be reached." }));
    both.deliver().await;
    both.told(ANNA, "Rex could not be reached.").await;
    assert!(both.transcript(&nova, Role::User)[0].starts_with("[mahcode: your message"));
}
