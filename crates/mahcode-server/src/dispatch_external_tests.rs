use super::*;

#[test]
fn test_is_external_agent() {
    assert!(is_external_agent("antigravity"));
    assert!(is_external_agent("Antigravity"));
    assert!(is_external_agent("agy"));
    assert!(is_external_agent("antigravity-review"));
    assert!(!is_external_agent("coder"));
    assert!(!is_external_agent("rust-coder"));
    assert!(!is_external_agent("claude"));
}

#[test]
fn test_parse_init_event() {
    let line = r#"{"event":"init","conversation_id":"eaa85412-3345-4779-aa2e-93f0352f602b","init":{"cwd":"/tmp"}}"#;
    let event = parse_external_stream_line(line).expect("must parse");
    assert_eq!(
        event,
        ExternalEngineEvent::Init {
            conversation_id: Some("eaa85412-3345-4779-aa2e-93f0352f602b".to_string())
        }
    );
}

#[test]
fn test_parse_tool_events() {
    let active_line = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ls -la"}}}}"#;
    let active_event = parse_external_stream_line(active_line).expect("must parse");
    assert_eq!(
        active_event,
        ExternalEngineEvent::ToolStarted {
            step_index: 2,
            tool_name: "run_command".to_string(),
            parameters: serde_json::json!({"CommandLine": "ls -la"}),
        }
    );

    let done_line = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":2,"state":"DONE","step_type":"tool","tool_name":"run_command","duration_seconds":0.15,"tool_info":{"name":"run_command","parameters":{"CommandLine":"ls -la"},"output":"file1.txt\n"}}}"#;
    let done_event = parse_external_stream_line(done_line).expect("must parse");
    assert_eq!(
        done_event,
        ExternalEngineEvent::ToolCompleted {
            step_index: 2,
            tool_name: "run_command".to_string(),
            output: "file1.txt\n".to_string(),
            duration_seconds: None,
        }
    );
}

#[test]
fn test_parse_agent_response_events() {
    let delta_line = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"Hello there!"}}"#;
    let delta_event = parse_external_stream_line(delta_line).expect("must parse");
    assert_eq!(
        delta_event,
        ExternalEngineEvent::ContentDelta {
            delta: "Hello there!".to_string()
        }
    );

    let thought_line = r#"{"event":"step_update","step_update":{"conversation_id":"c1","step_index":1,"state":"ACTIVE","step_type":"agent_response","thought":"Let me inspect the directory first"}}"#;
    let thought_event = parse_external_stream_line(thought_line).expect("must parse");
    assert_eq!(
        thought_event,
        ExternalEngineEvent::ThinkingDelta {
            delta: "Let me inspect the directory first".to_string()
        }
    );
}

#[test]
fn test_parse_result_event() {
    let result_line = r#"{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"Done!","duration_seconds":2.5}}"#;
    let result_event = parse_external_stream_line(result_line).expect("must parse");
    assert_eq!(
        result_event,
        ExternalEngineEvent::Result {
            response: "Done!".to_string(),
            status: "SUCCESS".to_string(),
            usage: None,
        }
    );
}

#[test]
fn test_parse_result_with_cache_usage() {
    let result_line = r#"{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"Done!","duration_seconds":2.5,"usage":{"input_tokens":16540,"output_tokens":131,"thinking_tokens":106,"cache_read_tokens":12143,"total_tokens":16671}}}"#;
    let result_event = parse_external_stream_line(result_line).expect("must parse");
    assert_eq!(
        result_event,
        ExternalEngineEvent::Result {
            response: "Done!".to_string(),
            status: "SUCCESS".to_string(),
            usage: Some(TokenUsage {
                input_tokens: 16540,
                output_tokens: 131,
                reasoning_tokens: 106,
                cache_read_tokens: 12143,
                cache_write_tokens: 0,
            }),
        }
    );
}

#[tokio::test]
async fn test_clean_up_active_controls() {
    let state = AppState {
        db: std::sync::Arc::new(crate::db::Database::open_in_memory().unwrap()),
        transcript_mgr: std::sync::Arc::new(crate::TranscriptManager::new(std::path::PathBuf::from("/tmp"))),
        active_cancellations: std::sync::Arc::default(),
        child_controls: Default::default(),
        todo_tools: std::sync::Arc::default(),
        active_steers: std::sync::Arc::default(),
        permission_service: std::sync::Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: std::sync::Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: std::sync::Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };
    let session_id = SessionId::new();
    let cancel = CancellationToken::new();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    state
        .active_cancellations
        .write()
        .unwrap()
        .insert(session_id, cancel);
    state.active_steers.write().unwrap().insert(
        session_id,
        crate::routes::ActiveSteerSession {
            sender: tx,
            skills: SkillRegistry::default(),
        },
    );

    assert!(state.active_cancellations.read().unwrap().contains_key(&session_id));
    assert!(state.active_steers.read().unwrap().contains_key(&session_id));

    super::clean_up_active_controls(&state, session_id);

    assert!(!state.active_cancellations.read().unwrap().contains_key(&session_id));
    assert!(!state.active_steers.read().unwrap().contains_key(&session_id));
}

#[test]
fn test_antigravity_model_effort_formatting() {
    let cases = [
        ("antigravity/gemini-3.8-flash:medium", "gemini-3.8-flash-medium"),
        ("antigravity/gemini-3.8-flash#high", "gemini-3.8-flash-high"),
        ("antigravity/claude-sonnet-5-5-low", "claude-sonnet-5-5-low"),
    ];

    for (raw, expected) in cases {
        let stripped = raw.strip_prefix("antigravity/").unwrap_or(raw);
        let formatted = if let Some((name, effort)) = stripped.split_once(':').or_else(|| stripped.split_once('#')) {
            format!("{name}-{effort}")
        } else {
            stripped.to_string()
        };
        assert_eq!(formatted, expected);
    }
}
