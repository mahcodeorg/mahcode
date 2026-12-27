//! Permission requests allowed or denied from Telegram.

use std::sync::atomic::AtomicBool;

use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionRequest, ToolError, ToolPermissionService,
};
use mahcode_core::{MessageId, SessionId};
use tokio::task::JoinHandle;

use super::*;

type Decision = JoinHandle<Result<PermissionDecision, ToolError>>;

pub(super) struct Waiting {
    pub decision: Decision,
    pub cancel: Arc<AtomicBool>,
}

pub(super) fn request(chat: &Chat, session: SessionId, prompt: SessionId, command: &str) -> Waiting {
    let dir = chat.dir.path().to_path_buf();
    let request = PermissionRequest {
        session_id: session,
        prompt_session_id: prompt,
        message_id: MessageId::new(),
        call_id: "c".into(),
        workspace_root: dir.clone(),
        tool_name: "shell".into(),
        arguments: json!({ "command": command }),
        canonical_target: dir.clone(),
        suggested_directory: dir,
        capability: PermissionCapability::Shell,
        protected_path: false,
        detail: Some(command.into()),
    };
    let service = chat.state.permission_service.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    Waiting {
        decision: tokio::spawn(async move { service.request_permission(request, flag).await }),
        cancel,
    }
}

/// A bot that reports important events, and a request of its session.
async fn asking(chat: &Chat, name: &str, command: &str) -> (BotRecord, Waiting) {
    let bot = chat.bot(name);
    chat.switch(&bot, true, true);
    let waiting = request(chat, bot.session_id, bot.session_id, command);
    chat.reply_containing("Permission needed").await;
    eventually("buttons", || chat.fake.buttons().len() == 2).await;
    (bot, waiting)
}

async fn decided(waiting: Waiting) -> PermissionDecision {
    tokio::time::timeout(Duration::from_secs(5), waiting.decision)
        .await
        .expect("a decision")
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn allow_once_and_deny_work_once_and_only_for_the_owner() {
    let chat = Chat::start().await;
    let (fox, waiting) = asking(&chat, "Fox", "rm -rf <build> && echo \u{202e}done").await;
    let sent = chat.reply_containing("Permission needed").await;
    assert!(sent.starts_with("🦊 <b>Fox</b>\n🔐"), "{sent}");
    assert!(
        sent.contains("<pre>rm -rf &lt;build&gt; &amp;&amp; echo \\u{202e}done</pre>"),
        "{sent}"
    );
    assert!(!sent.contains("Cut here"));
    let buttons = chat.fake.buttons();
    assert_eq!(buttons[0].0, "Allow once");
    assert_eq!(buttons[1].0, "Deny");
    assert!(!buttons[0].1.contains("rm") && !buttons[0].1.contains(&fox.session_id.to_string()));

    chat.fake.press(8, OWNER, &buttons[0].1);
    chat.fake.press(8, 8, &buttons[0].1);
    chat.fake.drained().await;
    assert!(!waiting.decision.is_finished() && chat.toasts().is_empty());

    // Typed text approves nothing.
    let id = chat.id_of("Permission needed");
    chat.fake
        .text(OWNER, "private", "yes allow it", Some((id, "x")));
    chat.reply_containing("Use the buttons").await;
    assert!(!waiting.decision.is_finished());

    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    assert_eq!(decided(waiting).await, PermissionDecision::AllowOnce);
    chat.edit_containing("<b>Allowed</b>").await;

    // The same button again cannot touch a newer request.
    let next = request(&chat, fox.session_id, fox.session_id, "second");
    chat.reply_containing("second").await;
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.toast_containing("Already handled").await;
    assert!(!next.decision.is_finished());
    eventually("new buttons", || chat.fake.buttons()[1].1 != buttons[1].1).await;
    chat.fake.press(OWNER, OWNER, &chat.fake.buttons()[1].1);
    assert_eq!(decided(next).await, PermissionDecision::Deny);
    chat.edit_containing("<b>Denied</b>").await;
}

#[tokio::test]
async fn a_long_command_is_cut_and_said_so() {
    let chat = Chat::start().await;
    let command = format!("{}\nrm -rf /tail", "echo a\n".repeat(40));
    let (_, _waiting) = asking(&chat, "Fox", &command).await;
    let sent = chat.reply_containing("Permission needed").await;
    assert!(sent.contains("The full text is in mahcode"), "{sent}");
    assert!(!sent.contains("rm -rf"));
}

#[tokio::test]
async fn decided_in_the_app_or_stopped_the_buttons_do_nothing() {
    let chat = Chat::start().await;
    let (fox, waiting) = asking(&chat, "Fox", "one").await;
    let buttons = chat.fake.buttons();
    let prompts = chat
        .state
        .permission_service
        .pending_for_session(fox.session_id);
    chat.state
        .permission_service
        .resolve(
            fox.session_id,
            &prompts[0].request_id,
            PermissionDecision::Deny,
        )
        .unwrap();
    assert_eq!(decided(waiting).await, PermissionDecision::Deny);
    chat.edit_containing("Denied in mahcode").await;
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.toast_containing("Already handled").await;

    let stopped = request(&chat, fox.session_id, fox.session_id, "two");
    chat.reply_containing("two").await;
    stopped.cancel.store(true, Ordering::SeqCst);
    chat.edit_containing("No longer needed").await;
}

#[tokio::test]
async fn a_press_racing_the_app_approves_nothing_extra() {
    let chat = Chat::start().await;
    let (fox, waiting) = asking(&chat, "Fox", "race").await;
    let buttons = chat.fake.buttons();
    let prompts = chat
        .state
        .permission_service
        .pending_for_session(fox.session_id);
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    let app = chat.state.permission_service.resolve(
        fox.session_id,
        &prompts[0].request_id,
        PermissionDecision::Deny,
    );
    let decision = decided(waiting).await;
    // Whoever was first won.
    let expected = if app.is_ok() {
        PermissionDecision::Deny
    } else {
        PermissionDecision::AllowOnce
    };
    assert_eq!(decision, expected);
    eventually("closed", || !chat.edits().is_empty()).await;
}

#[tokio::test]
async fn after_a_restart_an_old_button_approves_nothing() {
    let mut chat = Chat::start().await;
    let (fox, waiting) = asking(&chat, "Fox", "before").await;
    let buttons = chat.fake.buttons();
    chat.handle.stop().await;
    // The daemon restarts: the waiting tool is gone, a new one asks.
    waiting.decision.abort();
    let _ = waiting.decision.await;
    chat.state.permission_service = Arc::new(crate::PermissionCoordinator::new());
    chat.restart().await;
    chat.edit_containing("No longer needed").await;
    let next = request(&chat, fox.session_id, fox.session_id, "after");
    chat.reply_containing("after").await;
    chat.fake.press(OWNER, OWNER, &buttons[0].1);
    chat.toast_containing("Already handled").await;
    assert!(!next.decision.is_finished());
}

#[tokio::test]
async fn a_subagent_is_named_and_quiet_bots_are_not_asked() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    let mut child = Session::new("reviewer", "p", None);
    child.parent_session_id = Some(fox.session_id);
    child.title = Some("Review the diff".into());
    let child = chat.state.db.insert_session(&child).unwrap();

    // Important events off and no Telegram turn: nothing.
    let waiting = request(&chat, child, fox.session_id, "make");
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(chat.replies().is_empty(), "{:?}", chat.replies());

    chat.switch(&fox, true, true);
    let sent = chat.reply_containing("Permission needed").await;
    assert!(sent.contains("Worker: Review the diff"), "{sent}");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(chat.replies().len(), 1, "sent once");
    waiting.decision.abort();
}

#[tokio::test]
async fn a_request_during_a_telegram_turn_is_sent() {
    let chat = Chat::start().await;
    let fox = chat.bot("Fox");
    chat.bot_says(&fox, "hi").await;
    chat.shut_gate();
    chat.say("go");
    chat.running(&fox).await;
    let waiting = request(&chat, fox.session_id, fox.session_id, "build");
    chat.reply_containing("Permission needed").await;
    eventually("buttons", || chat.fake.buttons().len() == 2).await;
    chat.fake.press(OWNER, OWNER, &chat.fake.buttons()[0].1);
    assert_eq!(decided(waiting).await, PermissionDecision::AllowOnce);
    chat.open_gate();
}
