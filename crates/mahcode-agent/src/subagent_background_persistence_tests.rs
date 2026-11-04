use super::*;

#[tokio::test]
async fn test_background_subagent_publishes_completion_notification() {
    let registry = build_registry();
    let (tool, provider, event_bus, _dir) = build_provider_and_tool(registry);
    let result_sink = RecordingSubagentResultSink::default();
    let tool = tool
        .with_default_model("wirellm/main")
        .with_result_sink(Arc::new(result_sink.clone()));

    provider.queue_turn(ScriptedTurn {
        content: vec!["background done".into()],
        ..Default::default()
    });

    let params = json!({
        "agent": "rust-coder",
        "task": "run in background",
        "mode": "background",
    });

    let ctx = test_ctx();
    let mut rx = event_bus.subscribe();
    let result = tool.execute(&ctx, "call-6", params).await.unwrap();
    let status: serde_json::Value = serde_json::from_str(&result.output).unwrap();
    let child_id = status["child_session_id"].as_str().unwrap();

    // Should observe SubagentSpawned then SubagentCompleted.
    let mut saw_spawned = false;
    let mut saw_completed = false;
    for _ in 0..50 {
        if let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
            match event {
                SystemEvent::SubagentSpawned {
                    child_session_id,
                    agent,
                    ..
                } if child_session_id.to_string() == child_id && agent == "rust-coder" => {
                    saw_spawned = true;
                }
                SystemEvent::SubagentCompleted {
                    parent_session_id,
                    child_session_id,
                    success,
                    summary,
                } if child_session_id.to_string() == child_id => {
                    saw_completed = true;
                    assert!(success);
                    assert_eq!(parent_session_id, ctx.session_id);
                    assert_eq!(
                        summary, None,
                        "completion events must not duplicate reports"
                    );
                }
                _ => {}
            }
            if saw_spawned && saw_completed {
                break;
            }
        }
    }

    assert!(saw_spawned, "expected SubagentSpawned event");
    assert!(saw_completed, "expected SubagentCompleted event");
    assert_eq!(
        result_sink.reports.lock().unwrap().as_slice(),
        &[BackgroundSubagentResult {
            parent_session_id: ctx.session_id,
            child_session_id: mahcode_core::SessionId(child_id.parse().unwrap()),
            agent: "rust-coder".to_string(),
            success: true,
            summary: "background done".to_string(),
        }]
    );
    assert!(
        result_sink
            .sessions
            .lock()
            .unwrap()
            .iter()
            .any(|(session, model)| session.id.to_string() == child_id
                && model.as_deref() == Some("wirellm/main"))
    );
    let transcripts = result_sink.transcripts.lock().unwrap();
    let (transcript_id, messages) = transcripts
        .iter()
        .find(|(session_id, _)| session_id.to_string() == child_id)
        .expect("background child transcript is persisted");
    assert_eq!(transcript_id.to_string(), child_id);
    assert!(
        messages.iter().any(|message| {
            message.role == Role::User && message.content == "run in background"
        })
    );
    assert!(messages.iter().any(|message| {
        message.role == Role::Assistant && message.content == "background done"
    }));
    assert_eq!(
        result_sink.completions.lock().unwrap().as_slice(),
        &[(
            mahcode_core::SessionId(child_id.parse().unwrap()),
            mahcode_core::SessionStatus::Completed,
        )]
    );
    assert_eq!(
        result_sink.persistence_order.lock().unwrap().as_slice(),
        &["report", "terminal_status"],
        "the child must not appear terminal before its parent report is durable"
    );

    // The provider eventually served the child request.
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "main");
}
