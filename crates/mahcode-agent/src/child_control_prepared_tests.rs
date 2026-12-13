use std::sync::Arc;
use std::time::Duration;

use mahcode_core::{Message, MessageId, SessionId, tool::ToolRegistry};
use tokio::sync::oneshot;

use super::{ChildControlRegistry, ChildRunState, Reply, ScriptProvider, child_session, runner};
use crate::runner::SteerInput;
use tempfile::TempDir;

fn prepared_input(
    content: &str,
) -> (
    SteerInput,
    MessageId,
    oneshot::Receiver<bool>,
    oneshot::Receiver<oneshot::Sender<bool>>,
) {
    let id = MessageId::new();
    let (persistence_request, persistence_rx) = oneshot::channel();
    let (acknowledgment, acknowledgment_rx) = oneshot::channel();
    (
        SteerInput {
            id,
            content: content.into(),
            skill_context: String::new(),
            persistence_request,
            acknowledgment,
            interrupt: false,
        },
        id,
        acknowledgment_rx,
        persistence_rx,
    )
}

fn persistence_handshake(receiver: oneshot::Receiver<oneshot::Sender<bool>>) {
    tokio::spawn(async move {
        if let Ok(response) = receiver.await {
            let _ = response.send(true);
        }
    });
}

async fn wait_for_state(handle: &super::super::ChildControlHandle, state: ChildRunState) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while handle.state() != state {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("child reaches expected state");
}

#[tokio::test]
async fn interrupt_input_persists_then_restarts_same_session_with_stable_message_id() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child_id) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([
        Reply::Pending,
        Reply::Text("continued"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child_id,
            runner(
                child_id,
                Some(parent),
                provider,
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Running).await;

    let content = "continue with the existing work";
    let (input, id, acknowledgment, persistence_rx) = prepared_input(content);
    persistence_handshake(persistence_rx);
    assert!(handle.interrupt_and_inject_input(input).await.accepted());
    assert!(
        tokio::time::timeout(Duration::from_secs(2), acknowledgment)
            .await
            .unwrap()
            .unwrap()
    );
    wait_for_state(&handle, ChildRunState::Completed).await;

    let transcript = handle.transcript_snapshot().unwrap();
    assert!(transcript.iter().any(|message| {
        message.id == id && message.content == content && message.role == mahcode_core::Role::User
    }));
    assert!(
        transcript
            .iter()
            .any(|message| message.content == "prior history")
    );
    assert_eq!(handle.child_session_id(), child_id);
}

#[tokio::test]
async fn steer_input_is_applied_only_after_persistence_and_acknowledges_stable_id() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child_id) = child_session(parent);
    let provider = Arc::new(ScriptProvider::new([
        Reply::DelayedText("first answer"),
        Reply::Text("steer applied"),
    ]));
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child_id,
            runner(
                child_id,
                Some(parent),
                provider,
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Running).await;

    let content = "use the already established child session";
    let (input, id, acknowledgment, persistence_rx) = prepared_input(content);
    persistence_handshake(persistence_rx);
    assert!(handle.steer(input).await.accepted());
    assert!(
        tokio::time::timeout(Duration::from_secs(2), acknowledgment)
            .await
            .unwrap()
            .unwrap()
    );
    wait_for_state(&handle, ChildRunState::Completed).await;

    let transcript = handle.transcript_snapshot().unwrap();
    assert!(transcript.iter().any(|message| {
        message.id == id && message.content == content && message.role == mahcode_core::Role::User
    }));
}

#[tokio::test]
async fn rejected_interrupt_does_not_request_persistence_or_apply_message() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child_id) = child_session(parent);
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child_id,
            runner(
                child_id,
                Some(parent),
                Arc::new(ScriptProvider::new([Reply::Text("done")])),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Completed).await;

    let content = "must not persist";
    let (input, id, acknowledgment, persistence_rx) = prepared_input(content);
    assert!(!handle.interrupt_and_inject_input(input).await.accepted());
    assert!(!acknowledgment.await.unwrap());
    assert!(persistence_rx.await.is_err());
    assert!(
        !handle
            .transcript_snapshot()
            .unwrap()
            .iter()
            .any(|message: &Message| message.id == id || message.content == content)
    );
}

#[tokio::test]
async fn resume_input_keeps_child_session_and_history_after_cancel() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child_id) = child_session(parent);
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child_id,
            runner(
                child_id,
                Some(parent),
                Arc::new(ScriptProvider::new([
                    Reply::Pending,
                    Reply::Text("resumed"),
                ])),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Running).await;
    let before = handle.transcript_snapshot().unwrap();
    assert!(handle.cancel().await.accepted());
    wait_for_state(&handle, ChildRunState::Stopped).await;

    let content = "resume with this instruction";
    let (input, id, acknowledgment, persistence_rx) = prepared_input(content);
    persistence_handshake(persistence_rx);
    assert!(handle.resume_input(input).await.accepted());
    assert!(
        tokio::time::timeout(Duration::from_secs(2), acknowledgment)
            .await
            .unwrap()
            .unwrap()
    );
    wait_for_state(&handle, ChildRunState::Completed).await;

    assert_eq!(handle.child_session_id(), child_id);
    let after = handle.transcript_snapshot().unwrap();
    assert!(
        before
            .iter()
            .all(|old| after.iter().any(|new| new.id == old.id))
    );
    assert!(
        after
            .iter()
            .any(|message| message.id == id && message.content == content)
    );
}

#[tokio::test]
async fn completed_child_cannot_be_resumed_into_a_second_lifetime_report() {
    let workspace = TempDir::new().unwrap();
    let parent = SessionId::new();
    let (_, child_id) = child_session(parent);
    let registry = ChildControlRegistry::new();
    let handle = registry
        .spawn(
            parent,
            child_id,
            runner(
                child_id,
                Some(parent),
                Arc::new(ScriptProvider::new([Reply::Text("finished")])),
                ToolRegistry::new(),
                &workspace,
            ),
            "initial".into(),
            None,
        )
        .unwrap();
    wait_for_state(&handle, ChildRunState::Completed).await;

    let (input, _, acknowledgment, persistence_rx) = prepared_input("cannot resume completed");
    assert!(!handle.resume_input(input).await.accepted());
    assert!(!acknowledgment.await.unwrap());
    assert!(persistence_rx.await.is_err());
}
