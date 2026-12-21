//! Provider retry tests, nested under `runner_tests` to reuse its fixtures.

use super::*;

#[tokio::test]
async fn transient_stream_error_retries_without_persisting_partial_output_or_tools() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_provider_retries: 1,
            ..Default::default()
        },
    );
    provider.queue_turn(ScriptedTurn {
        content: vec!["partial".into()],
        tool_calls: vec![ToolCall {
            id: "discarded-call".into(),
            name: "read".into(),
            arguments: json!({ "path": "README.md" }),
        }],
        // Content and a complete tool call reach the client, then the
        // transport fails before the provider signals a completed stream.
        stream_error_after: Some((2, "connection reset".into())),
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["fresh answer".into()],
        ..Default::default()
    });
    let tool_log = Arc::new(Mutex::new(Vec::new()));
    runner.tools_mut().register(Arc::new(MockTool::new(
        "read",
        "should not run",
        Duration::ZERO,
        Arc::clone(&tool_log),
    )));

    let mut rx = event_bus.subscribe();
    let result = runner
        .run_turn(Some("answer once"), CancellationToken::new())
        .await
        .expect("retry succeeds");
    assert!(matches!(result, TurnResult::Completed { .. }));
    assert_eq!(provider.requests().len(), 2);
    assert!(tool_log.lock().unwrap().is_empty());

    let messages = runner.messages();
    assert_eq!(
        messages.len(),
        2,
        "only the user and successful answer persist"
    );
    assert_eq!(messages[1].content, "fresh answer");
    assert!(messages[1].tool_calls.is_empty());

    let events = collect_events(&mut rx).await;
    let partial_message_id = events.iter().find_map(|event| match event {
        SystemEvent::TokenDelta {
            message_id, delta, ..
        } if delta == "partial" => Some(*message_id),
        _ => None,
    });
    let retry = events.iter().find_map(|event| match event {
        SystemEvent::ProviderRetry {
            message_id,
            attempt,
            max_retries,
            error,
            retry_in_seconds,
            ..
        } => Some((
            *message_id,
            *attempt,
            *max_retries,
            error.as_str(),
            *retry_in_seconds,
        )),
        _ => None,
    });
    let (retry_message_id, attempt, max_retries, error, retry_in_seconds) =
        retry.expect("retry progress is published");
    assert_eq!(partial_message_id, Some(retry_message_id));
    assert_eq!(attempt, 1);
    assert_eq!(max_retries, 1);
    assert_eq!(error, "stream error: connection reset");
    assert_eq!(retry_in_seconds, 3);
    assert!(events.iter().any(|event| matches!(
        event,
        SystemEvent::TokenDelta { message_id, delta, .. }
            if *message_id == retry_message_id && delta == "fresh answer"
    )));
}

#[tokio::test]
async fn retry_wait_is_cancellable_and_does_not_start_another_attempt() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_provider_retries: 3,
            ..Default::default()
        },
    );
    provider.queue_turn(ScriptedTurn {
        stream_start_error: Some("connection reset".into()),
        ..Default::default()
    });
    let token = CancellationToken::new();
    let cancel_after_retry = token.clone();
    let mut rx = event_bus.subscribe();
    let cancel_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if matches!(event, SystemEvent::ProviderRetry { .. }) {
                cancel_after_retry.cancel();
                break;
            }
        }
    });

    let error = runner
        .run_turn(Some("cancel during retry"), token)
        .await
        .expect_err("cancellation wins during the backoff");
    cancel_task.await.expect("cancellation listener joined");
    assert!(matches!(error, AgentError::Cancelled));
    assert_eq!(provider.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn idle_stream_timeout_publishes_retry_and_cancels_before_next_attempt() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_provider_retries: 1,
            ..Default::default()
        },
    );
    provider.queue_turn(ScriptedTurn {
        // The mock stalls before yielding its first chunk. Tokio's paused
        // clock advances directly to the runner's 60-second idle deadline.
        delay_ms: 61_000,
        // Keep a nonterminal first chunk so the mock applies its configured
        // delay before the terminal Done chunk.
        usage: Some(TokenUsage::default()),
        ..Default::default()
    });
    let token = CancellationToken::new();
    let cancel_after_retry = token.clone();
    let mut rx = event_bus.subscribe();
    let retry_event = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let SystemEvent::ProviderRetry { error, .. } = event {
                cancel_after_retry.cancel();
                return error;
            }
        }
        panic!("runner ended without publishing a provider retry event");
    });

    let result = runner.run_turn(Some("retry a stalled stream"), token).await;
    assert!(matches!(result, Err(AgentError::Cancelled)));
    let error = retry_event.await.unwrap();
    assert!(error.contains("provider stream sent no event for 60 seconds"));
    assert_eq!(provider.requests().len(), 1);
}

#[tokio::test]
async fn non_transient_provider_errors_are_not_retried() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        authentication_error: Some("invalid key".into()),
        ..Default::default()
    });
    let mut rx = event_bus.subscribe();

    let error = runner
        .run_turn(Some("do not retry"), CancellationToken::new())
        .await
        .expect_err("non-transient error is returned");
    assert!(matches!(
        error,
        AgentError::Provider(ProviderError::Authentication(_))
    ));
    assert_eq!(provider.requests().len(), 1);
    assert!(
        collect_events(&mut rx)
            .await
            .iter()
            .all(|event| !matches!(event, SystemEvent::ProviderRetry { .. }))
    );
}

#[test]
fn runner_config_defaults_to_ten_provider_retries() {
    assert_eq!(RunnerConfig::default().max_provider_retries, 10);
}

#[tokio::test]
async fn long_usage_window_rate_limit_fails_fast_with_guidance() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, event_bus) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        rate_limit_error: Some("Provider usage limit reached (5-hour, resets in 1h 14m)".into()),
        ..Default::default()
    });
    let mut rx = event_bus.subscribe();

    let error = runner
        .run_turn(Some("hit the window"), CancellationToken::new())
        .await
        .expect_err("long quota window is not retried");
    let text = error.to_string();
    assert!(text.contains("resets in 1h 14m"), "{text}");
    assert!(text.contains("send a message"), "{text}");
    assert_eq!(provider.requests().len(), 1);
    assert!(
        collect_events(&mut rx)
            .await
            .iter()
            .all(|event| !matches!(event, SystemEvent::ProviderRetry { .. }))
    );
}

#[tokio::test(start_paused = true)]
async fn short_rate_limit_is_still_retried() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _event_bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_provider_retries: 1,
            ..Default::default()
        },
    );
    provider.queue_turn(ScriptedTurn {
        rate_limit_error: Some("Too many requests".into()),
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["ok".into()],
        ..Default::default()
    });
    runner
        .run_turn(Some("retry"), CancellationToken::new())
        .await
        .expect("retried after a generic 429");
    assert_eq!(provider.requests().len(), 2);
}
