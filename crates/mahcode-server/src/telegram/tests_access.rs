//! Folder access requests over Telegram: who gets the message, what a press
//! does, and that the answer reaches the bot once.

#[cfg(unix)]
use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::personal::access::deliver;
use crate::personal::access::requests::{self, Answer};
use crate::personal::access::store::{Request, Status};

struct Asked {
    both: Both,
    nova: BotRecord,
    /// Holds the folders asked for.
    outside: TempDir,
}

impl Asked {
    async fn start() -> Self {
        Self::start_with(timing()).await
    }

    async fn start_with(timing: Timing) -> Self {
        let both = Both::start_with(timing).await;
        let nova = both.bot("Nova");
        Self {
            both,
            nova,
            outside: TempDir::new().unwrap(),
        }
    }

    fn folder(&self, name: &str) -> String {
        let path = self.outside.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap().to_string_lossy().into_owned()
    }

    fn ask(&self, path: &str) -> Request {
        requests::ask(
            &self.both.chat.state,
            &self.nova,
            path,
            true,
            "I need <the> files",
        )
        .unwrap()
    }

    fn request(&self, id: &str) -> Request {
        self.both.chat.state.db.access_request(id).unwrap().unwrap()
    }

    fn granted(&self) -> Vec<(String, bool)> {
        let folders = self.both.chat.state.db.bot_folders(&self.nova.id).unwrap();
        folders.into_iter().map(|f| (f.path, f.write)).collect()
    }

    /// What the bot's chat was told.
    fn told_bot(&self) -> Vec<String> {
        let notices = self.both.chat.heard(&self.nova);
        notices
            .into_iter()
            .filter(|m| m.starts_with("[mahcode: "))
            .collect()
    }

    async fn deliver(&self) {
        for task in deliver::pass(&self.both.chat.state) {
            task.await.unwrap();
        }
    }
}

/// The message and buttons about `path` on one side of the fake server.
async fn card(side: &FakeTelegram, path: &str) -> (String, Vec<(String, String)>) {
    eventually(path, || side.sent().iter().any(|(_, t)| t.contains(path))).await;
    let text = side
        .sent()
        .into_iter()
        .rev()
        .find(|(_, t)| t.contains(path))
        .unwrap()
        .1;
    eventually("buttons", || !side.buttons().is_empty()).await;
    (text, side.buttons())
}

fn edits(side: &FakeTelegram) -> Vec<String> {
    let data = side.data.lock().unwrap();
    data.edits
        .iter()
        .filter_map(|e| e["text"].as_str().map(String::from))
        .collect()
}

fn data_of(buttons: &[(String, String)], label: &str) -> String {
    buttons
        .iter()
        .find(|(text, _)| text == label)
        .unwrap()
        .1
        .clone()
}

#[tokio::test]
async fn the_system_bot_delivers_and_a_press_allows_once() {
    let asked = Asked::start().await;
    let docs = asked.folder("docs");
    let request = asked.ask(&docs);
    let (text, buttons) = card(&asked.both.chat.fake, &docs).await;
    assert!(text.contains("<b>Nova</b>"), "{text}");
    assert!(text.contains("Read and change"), "{text}");
    assert!(
        text.contains("The bot's words:") && text.contains("I need &lt;the&gt; files"),
        "{text}"
    );
    let labels: Vec<&str> = buttons.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(labels, ["Allow", "Read only", "Deny"]);

    let fake = &asked.both.chat.fake;
    fake.press(OWNER, OWNER, &data_of(&buttons, "Read only"));
    eventually("closed", || {
        edits(fake).iter().any(|e| e.contains("Allowed: read only"))
    })
    .await;
    assert_eq!(asked.request(&request.id).status, Status::ReadOnly);
    assert_eq!(asked.granted(), [(docs.clone(), false)]);
    // The other button of the same message changes nothing.
    fake.press(OWNER, OWNER, &data_of(&buttons, "Allow"));
    asked.both.chat.toast_containing("Already handled").await;
    assert_eq!(asked.granted(), [(docs.clone(), false)]);

    asked.deliver().await;
    asked.deliver().await;
    let told = asked.told_bot();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("but not to change"), "{told:?}");
}

#[tokio::test]
async fn an_answer_in_the_app_closes_the_message_and_an_old_button_stays_old() {
    let asked = Asked::start().await;
    let docs = asked.folder("docs");
    let first = asked.ask(&docs);
    let fake = asked.both.chat.fake.clone();
    let (_, old) = card(&fake, &docs).await;
    requests::decide(&asked.both.chat.state, &first.id, Answer::Deny).unwrap();
    eventually("closed", || {
        edits(&fake).iter().any(|e| e.contains("<b>Denied</b>"))
    })
    .await;

    let other = asked.folder("other");
    let second = asked.ask(&other);
    card(&fake, &other).await;
    fake.press(OWNER, OWNER, &data_of(&old, "Allow"));
    asked.both.chat.toast_containing("Already handled").await;
    assert_eq!(asked.request(&second.id).status, Status::Pending);
    assert!(asked.granted().is_empty());
}

#[tokio::test]
async fn a_chosen_paired_bot_delivers_and_unpairing_falls_back() {
    let asked = Asked::start().await;
    let rex = asked.both.bot("Rex");
    asked.both.pair(ANNA, &rex).await;
    let state = &asked.both.chat.state;
    let options = TelegramHandle::access_options(state, &asked.nova.id);
    let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Rex"]);
    state
        .db
        .set_access_via(&asked.nova.id, Some(&rex.id))
        .unwrap();

    let docs = asked.folder("docs");
    let request = asked.ask(&docs);
    let pal = asked.both.pal.clone();
    let (text, buttons) = card(&pal, &docs).await;
    assert!(text.contains("<b>Nova</b>"), "the asking bot: {text}");
    let fake = &asked.both.chat.fake;
    assert!(!fake.sent().iter().any(|(_, t)| t.contains(&docs)));

    asked.both.personal().unpair(&rex.id).unwrap();
    card(fake, &docs).await;
    // The message Rex delivered no longer answers it.
    pal.press(ANNA, ANNA, &data_of(&buttons, "Allow"));
    asked.both.settle().await;
    assert_eq!(asked.request(&request.id).status, Status::Pending);
}

#[tokio::test]
async fn the_paired_person_of_the_chosen_bot_can_allow() {
    let asked = Asked::start().await;
    let rex = asked.both.bot("Rex");
    asked.both.pair(ANNA, &rex).await;
    let state = &asked.both.chat.state;
    state
        .db
        .set_access_via(&asked.nova.id, Some(&rex.id))
        .unwrap();
    let docs = asked.folder("docs");
    let request = asked.ask(&docs);
    let pal = asked.both.pal.clone();
    let (_, buttons) = card(&pal, &docs).await;
    pal.press(ANNA, ANNA, &data_of(&buttons, "Allow"));
    eventually("closed", || {
        edits(&pal).iter().any(|e| e.contains("<b>Allowed</b>"))
    })
    .await;
    assert_eq!(asked.request(&request.id).status, Status::Allowed);
    assert_eq!(asked.granted(), [(docs, true)]);
}

#[tokio::test]
async fn a_request_survives_a_restart() {
    let mut asked = Asked::start().await;
    let docs = asked.folder("docs");
    let request = asked.ask(&docs);
    let fake = asked.both.chat.fake.clone();
    let (_, buttons) = card(&fake, &docs).await;
    asked.both.chat.restart().await;
    fake.press(OWNER, OWNER, &data_of(&buttons, "Allow"));
    eventually("closed", || {
        edits(&fake).iter().any(|e| e.contains("<b>Allowed</b>"))
    })
    .await;
    assert_eq!(asked.request(&request.id).status, Status::Allowed);
    let sent = fake
        .sent()
        .iter()
        .filter(|(_, t)| t.contains(&docs))
        .count();
    assert_eq!(sent, 1, "not sent again after the restart");
}

/// How often the folder `path` was asked about.
fn asked_times(side: &FakeTelegram, path: &str) -> usize {
    let sent = side.sent();
    sent.iter().filter(|(_, t)| t.contains(path)).count()
}

#[tokio::test]
async fn a_stop_between_sending_and_saving_waits_for_the_save() {
    let mut asked = Asked::start().await;
    let docs = asked.folder("docs");
    let fake = asked.both.chat.fake.clone();
    let answer = fake.hold_sends();
    let request = asked.ask(&docs);
    // Telegram has the message; mahcode has not heard its id yet.
    let (_, buttons) = card(&fake, &docs).await;
    let handle = asked.both.chat.handle.clone();
    let stop = tokio::spawn(async move { handle.stop().await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!stop.is_finished(), "the stop waits for the send");
    answer.add_permits(100);
    stop.await.unwrap();

    asked.both.chat.restart().await;
    fake.press(OWNER, OWNER, &data_of(&buttons, "Allow"));
    eventually("closed", || {
        edits(&fake).iter().any(|e| e.contains("<b>Allowed</b>"))
    })
    .await;
    assert_eq!(asked.request(&request.id).status, Status::Allowed);
    assert_eq!(asked_times(&fake, &docs), 1);
}

#[tokio::test]
async fn a_send_without_an_answer_does_not_hang_the_stop_and_is_repeated() {
    let mut asked = Asked::start_with(Timing {
        stop_wait: Duration::from_millis(100),
        ..timing()
    })
    .await;
    let docs = asked.folder("docs");
    let fake = asked.both.chat.fake.clone();
    let answer = fake.hold_sends();
    asked.ask(&docs);
    card(&fake, &docs).await;
    tokio::time::timeout(Duration::from_secs(3), asked.both.chat.handle.stop())
        .await
        .expect("the stop gives up");

    answer.add_permits(100);
    asked.both.chat.restart().await;
    // Whether the first one arrived is unknown, so it is not lost.
    eventually("sent again", || asked_times(&fake, &docs) == 2).await;
}

#[tokio::test]
async fn a_private_bots_reason_is_not_sent() {
    let asked = Asked::start().await;
    asked
        .both
        .chat
        .state
        .db
        .set_bot_private(&asked.nova, true)
        .unwrap();
    let docs = asked.folder("docs");
    asked.ask(&docs);
    let (text, _) = card(&asked.both.chat.fake, &docs).await;
    assert!(!text.contains("files"), "{text}");
    assert!(text.contains("hidden while its chat is private"), "{text}");
}

// Unix only: a locked bot asking for a folder; Windows refuses its turns.
#[cfg(unix)]
#[tokio::test]
async fn the_person_who_was_writing_gets_the_follow_up() {
    let asked = Asked::start().await;
    asked.both.pair(ANNA, &asked.nova).await;
    let docs = asked.folder("docs");
    let model = &asked.both.chat.model;
    model.tools.lock().unwrap().push_back((
        "request_access",
        json!({ "path": docs, "access": "read", "reason": "to read them" }),
    ));
    model
        .answers
        .lock()
        .unwrap()
        .push_back("I asked for it.".into());
    asked.both.write(ANNA, "what is in my docs?");
    asked.both.told(ANNA, "I asked for it.").await;

    let fake = &asked.both.chat.fake;
    let (_, buttons) = card(fake, &docs).await;
    fake.press(OWNER, OWNER, &data_of(&buttons, "Allow"));
    eventually("answered", || asked.granted() == [(docs.clone(), false)]).await;
    model
        .answers
        .lock()
        .unwrap()
        .push_back("Now I can see them.".into());
    asked.deliver().await;
    asked.both.told(ANNA, "Now I can see them.").await;
}
