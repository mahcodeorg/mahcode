//! What gives a push and what does not. The relay is a local recorder.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::tool::{PermissionCapability, PermissionRequest, ToolPermissionService as _};
use mahcode_core::{Message, MessageId, Session, SessionId, SessionStatus, SystemEvent};
use serde_json::json;
use tokio::task::JoinHandle;

use super::db::{DeviceKind, PushRegistration};
use super::notifier::{Timing, spawn_with};
use super::test_support::*;
use crate::automation_test_support::{Harness, PROJECT, harness};
use crate::db::ToolCallRecord;
use crate::push_types::{PushEnvironment, PushPlatform};

pub(super) const GRACE: Duration = Duration::from_millis(150);
/// Long enough for every waiting push to have left.
const SETTLE: Duration = Duration::from_millis(700);

pub(super) struct World {
    pub harness: Harness,
    pub relay: Fake,
    notifier: JoinHandle<()>,
}

impl Drop for World {
    fn drop(&mut self) {
        self.notifier.abort();
    }
}

pub(super) async fn world() -> World {
    world_with(Timing {
        grace: GRACE,
        burst: Duration::from_secs(30),
        compaction: Duration::from_secs(30),
    })
    .await
}

pub(super) async fn world_with(timing: Timing) -> World {
    let relay = fake(Arc::new(|request| {
        if request.method == "GET" {
            (200, json!({ "apns": true, "fcm": true }))
        } else {
            (200, json!({ "results": [] }))
        }
    }))
    .await;
    let harness = harness();
    connect_daemon(&harness.state, harness.dir.path(), &relay.url, "m");
    harness
        .state
        .db
        .register_push_device(PushRegistration {
            platform: PushPlatform::Apns,
            token: APNS_TOKEN,
            app_id: "dev.mahcode.app",
            environment: PushEnvironment::Production,
            device_name: None,
            include_title: None,
            kinds: None,
            relay_device_id: None,
        })
        .unwrap();
    let notifier = spawn_with(harness.state.clone(), timing);
    World {
        harness,
        relay,
        notifier,
    }
}

impl World {
    /// `(kind, session_id)` of every push that left.
    pub(super) async fn pushes(&self) -> Vec<(String, String)> {
        tokio::time::sleep(SETTLE).await;
        self.relay
            .requests()
            .iter()
            .filter(|r| r.method == "POST")
            .map(|r| {
                let body = r.json();
                (
                    body["kind"].as_str().unwrap().to_string(),
                    body["session_id"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    pub(super) fn session(&self, parent: Option<SessionId>) -> SessionId {
        let id = SessionId::new();
        let now = Utc::now();
        self.harness
            .state
            .db
            .insert_session(&Session {
                id,
                project_id: PROJECT.into(),
                parent_session_id: parent,
                agent: "Code".into(),
                title: Some("t".into()),
                status: SessionStatus::Running,
                messages: Vec::new(),
                created_at: now,
                updated_at: now,
            })
            .unwrap();
        id
    }

    pub(super) fn end_turn(&self, id: SessionId, status: SessionStatus, outcome: &str) {
        let state = &self.harness.state;
        state.db.finish_session_run(&id, status, outcome).unwrap();
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id: id,
            status,
        });
    }

    pub(super) fn finish(&self, id: SessionId) {
        self.end_turn(id, SessionStatus::Idle, "completed");
    }

    pub(super) fn ask(&self, id: SessionId) -> MessageId {
        let state = &self.harness.state;
        let message_id = state
            .db
            .insert_message(&Message::assistant(id, "asking"))
            .unwrap();
        state
            .db
            .insert_tool_call(&ToolCallRecord {
                id: format!("{message_id}:call"),
                session_id: id,
                message_id: Some(message_id),
                tool_name: "question".into(),
                arguments: json!({}),
                result: None,
                is_error: false,
                duration_ms: None,
                created_at: Utc::now(),
            })
            .unwrap();
        let _ = state.event_bus.publish(SystemEvent::QuestionRequested {
            session_id: id,
            message_id,
            call_id: "call".into(),
            question: "Which one?".into(),
            options: Vec::new(),
            multi: false,
        });
        message_id
    }

    pub(super) fn need_permission(&self, id: SessionId, prompt: SessionId) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let service = self.harness.state.permission_service.clone();
        let root = self.harness.dir.path().to_path_buf();
        let request = PermissionRequest {
            session_id: id,
            prompt_session_id: prompt,
            message_id: MessageId::new(),
            call_id: "c".into(),
            workspace_root: root.clone(),
            tool_name: "shell".into(),
            arguments: json!({}),
            canonical_target: root.clone(),
            suggested_directory: root,
            capability: PermissionCapability::Shell,
            protected_path: false,
            detail: None,
        };
        let flag = cancel.clone();
        tokio::spawn(async move {
            let _ = service.request_permission(request, flag).await;
        });
        cancel
    }
}

pub(super) fn push(kind: &str, id: SessionId) -> (String, String) {
    (kind.to_string(), id.to_string())
}

#[tokio::test]
async fn a_finished_and_a_failed_chat_push_once_each() {
    let world = world().await;
    let done = world.session(None);
    let failed = world.session(None);
    world.finish(done);
    world.finish(done);
    world.end_turn(failed, SessionStatus::Faulted, "failed");
    let mut pushes = world.pushes().await;
    pushes.sort();
    assert_eq!(
        pushes,
        [push("turn_failed", failed), push("turn_finished", done)]
    );
}

#[tokio::test]
async fn no_finished_push_for_subagents_owned_hidden_read_or_stopped_chats() {
    let world = world().await;
    let db = &world.harness.state.db;
    let top = world.session(None);
    let subagent = world.session(Some(top));
    let owned = world.session(None);
    db.set_session_owner(&owned, Some(&top)).unwrap();
    let hidden = world.session(None);
    db.set_session_hidden(&hidden, true).unwrap();
    let stopped = world.session(None);
    let read = world.session(None);
    let next_turn = world.session(None);

    world.finish(subagent);
    world.finish(owned);
    world.finish(hidden);
    world.end_turn(stopped, SessionStatus::Idle, "cancelled");
    world.finish(read);
    db.set_session_read_at(read, Some(Utc::now())).unwrap();
    world.finish(next_turn);
    db.update_session_status(&next_turn, SessionStatus::Running)
        .unwrap();

    assert_eq!(world.pushes().await, []);
}

#[tokio::test]
async fn a_question_is_not_swallowed_by_an_earlier_finished() {
    let world = world().await;
    let id = world.session(None);
    world.finish(id);
    tokio::time::sleep(GRACE * 3).await;
    world.ask(id);
    world.end_turn(id, SessionStatus::Idle, "input_required");
    assert_eq!(
        world.pushes().await,
        [push("turn_finished", id), push("needs_input", id)]
    );
}

#[tokio::test]
async fn one_burst_gives_the_question_only() {
    let world = world().await;
    let id = world.session(None);
    world.finish(id);
    world.ask(id);
    assert_eq!(world.pushes().await, [push("needs_input", id)]);
}

#[tokio::test]
async fn a_subagent_that_needs_the_person_points_at_the_chat_to_open() {
    let world = world().await;
    let top = world.session(None);
    let subagent = world.session(Some(top));
    let cancel = world.need_permission(subagent, top);
    assert_eq!(world.pushes().await, [push("permission", top)]);
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[tokio::test]
async fn an_answered_or_read_prompt_gives_nothing() {
    let world = world().await;
    let state = &world.harness.state;
    let answered = world.session(None);
    let message = world.ask(answered);
    state
        .db
        .answer_question_call(&answered, message, "call", "this")
        .unwrap();
    let seen = world.session(None);
    world.ask(seen);
    // The notifier has to see the event before the client marks it read.
    tokio::time::sleep(Duration::from_millis(50)).await;
    state
        .db
        .set_session_read_at(seen, Some(Utc::now()))
        .unwrap();
    assert_eq!(world.pushes().await, []);
}

#[tokio::test]
async fn a_switched_off_kind_is_not_sent() {
    let world = world().await;
    let db = &world.harness.state.db;
    let device = db.push_devices().unwrap().remove(0);
    db.update_push_device(&device.id, None, Some(&[DeviceKind::NeedsInput]))
        .unwrap();
    let id = world.session(None);
    world.finish(id);
    assert_eq!(world.pushes().await, []);
}
