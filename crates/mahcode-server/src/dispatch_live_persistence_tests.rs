use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Notify;
use tower::ServiceExt;

struct PausedChildProvider {
    calls: AtomicUsize,
    child_waiting: Notify,
    release_child: Notify,
}

#[async_trait]
impl LlmProvider for PausedChildProvider {
    fn provider_name(&self) -> &'static str {
        "paused-child"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let chunks = match self.calls.fetch_add(1, Ordering::SeqCst) {
            0 => vec![
                StreamChunk::Content("Starting the review.".into()),
                StreamChunk::ToolCall(ToolCallDelta {
                    index: 0,
                    id: Some("spawn-1".into()),
                    name: Some("spawn_agent".into()),
                    arguments_delta: r#"{"agent":"rust-coder","task":"review this"}"#.into(),
                }),
                StreamChunk::Done(None),
            ],
            1 => {
                self.child_waiting.notify_one();
                self.release_child.notified().await;
                vec![
                    StreamChunk::Content("Child finished.".into()),
                    StreamChunk::Done(None),
                ]
            }
            _ => vec![
                StreamChunk::Content("Review finished.".into()),
                StreamChunk::Done(None),
            ],
        };
        Ok(Box::pin(iter(chunks.into_iter().map(Ok))))
    }
}

async fn api_messages(state: &AppState, session_id: SessionId) -> Vec<crate::db::MessageRecord> {
    let response = crate::build_router(state.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/sessions/{session_id}/messages"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

#[tokio::test]
async fn running_parent_history_is_available_and_remains_unique_after_completion() {
    let Fixture {
        mut state,
        session_id,
        _temp_dir,
        ..
    } = fixture();
    let agent_dir = _temp_dir.path().join(".mc/agents");
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::write(
        agent_dir.join("rust-coder.md"),
        "---\nname: rust-coder\ndescription: Reviews code\n---\nReview carefully.",
    )
    .unwrap();
    let provider = Arc::new(PausedChildProvider {
        calls: AtomicUsize::new(0),
        child_waiting: Notify::new(),
        release_child: Notify::new(),
    });
    state.provider = Some(provider.clone());
    let task = tokio::spawn(dispatch_turn(
        state.clone(),
        session_id,
        "Review it".into(),
        None,
    ));
    tokio::time::timeout(Duration::from_secs(5), provider.child_waiting.notified())
        .await
        .unwrap();

    let live = api_messages(&state, session_id).await;
    assert_eq!(live.len(), 2);
    assert_eq!(live[0].content, "Review it");
    assert_eq!(live[1].content, "Starting the review.");
    assert_eq!(live[1].tool_calls.len(), 1);
    assert_eq!(live[1].tool_calls[0].tool_name, "spawn_agent");
    assert!(live[1].tool_calls[0].result.is_none());

    provider.release_child.notify_one();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    let finished = api_messages(&state, session_id).await;
    assert_eq!(finished.iter().filter(|m| m.id == live[1].id).count(), 1);
    let spawn = finished.iter().find(|m| m.id == live[1].id).unwrap();
    assert_eq!(spawn.tool_calls.len(), 1);
    assert!(spawn.tool_calls[0].result.is_some());
    assert!(finished.iter().any(|m| m.content == "Review finished."));
}
