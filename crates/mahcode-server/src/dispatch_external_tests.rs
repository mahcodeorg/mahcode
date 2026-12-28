use super::*;
use mahcode_agent::runner::CancellationToken;
use mahcode_agent::SkillRegistry;
use mahcode_core::TokenUsage;

#[test]
fn test_is_external_agent() {
    assert!(is_external_agent("antigravity"));
    assert!(is_external_agent("Antigravity"));
    assert!(is_external_agent("agy"));
    assert!(is_external_agent("antigravity-review"));
    assert!(is_external_agent("claude-code"));
    assert!(is_external_agent("claude-cli"));
    assert!(!is_external_agent("coder"));
    assert!(!is_external_agent("rust-coder"));
}

#[test]
fn test_detect_external_engine() {
    // 1. Antigravity via model
    assert_eq!(
        detect_external_engine(Some("antigravity/gemini-3.8-flash"), "coder", None),
        Some(ExternalEngineKind::Antigravity)
    );
    assert_eq!(
        detect_external_engine(Some("agy/default"), "coder", None),
        Some(ExternalEngineKind::Antigravity)
    );

    // 2. Claude Code via model
    assert_eq!(
        detect_external_engine(Some("claude-code/claude-3-7-sonnet"), "coder", None),
        Some(ExternalEngineKind::ClaudeCode)
    );
    assert_eq!(
        detect_external_engine(Some("claude-cli/sonnet"), "coder", None),
        Some(ExternalEngineKind::ClaudeCode)
    );

    // 3. Native provider models win even if session agent is external
    assert_eq!(
        detect_external_engine(Some("opencode-go/deepseek-v4.1-flash"), "antigravity", Some("antigravity/default")),
        None
    );
    assert_eq!(
        detect_external_engine(Some("wirellm/main"), "claude-code", Some("claude-code/default")),
        None
    );

    // 4. Fallback to session agent when model is None
    assert_eq!(
        detect_external_engine(None, "antigravity", None),
        Some(ExternalEngineKind::Antigravity)
    );
    assert_eq!(
        detect_external_engine(None, "claude-code", None),
        Some(ExternalEngineKind::ClaudeCode)
    );
    assert_eq!(
        detect_external_engine(None, "coder", None),
        None
    );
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
            duration_seconds: Some(0.15),
            parameters: Some(serde_json::json!({"CommandLine": "ls -la"})),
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
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 16540,
                output_tokens: 131,
                reasoning_tokens: 106,
                cache_read_tokens: 12143,
                cache_write_tokens: 0,
                ..Default::default()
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
        active_migrations: Default::default(),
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
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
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
            waiting: Default::default(),
            forceable: true,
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

#[test]
fn engines_without_a_note_flag_carry_the_identity_note_in_stdin() {
    assert!(crate::external_turn::identity_note_in_stdin(ExternalEngineKind::Antigravity));
    assert!(crate::external_turn::identity_note_in_stdin(ExternalEngineKind::Codex));
    assert!(!crate::external_turn::identity_note_in_stdin(ExternalEngineKind::ClaudeCode));
}

#[test]
fn model_change_marker_decision() {
    use crate::external_turn::needs_model_change_marker as needs;
    let ag = ExternalEngineKind::Antigravity;
    assert!(needs(ag, "antigravity/gemini-new", Some("antigravity/gemini-old")));
    assert!(!needs(ag, "antigravity/Gemini-Pro#high", Some("antigravity/gemini-pro")), "effort suffix and case ignored");
    assert!(!needs(ag, "antigravity/gemini-new", None), "nothing stored yet");
    assert!(!needs(ExternalEngineKind::ClaudeCode, "claude-code/haiku", Some("claude-code/opus")), "never for Claude");
    assert!(needs(ExternalEngineKind::Codex, "codex/gpt-6-sol", Some("codex/gpt-6-luna#high")));
}

#[test]
fn codex_routing() {
    assert!(is_external_agent("codex"));
    assert_eq!(detect_external_engine(Some("codex/gpt-6-luna"), "coder", None), Some(ExternalEngineKind::Codex));
    assert_eq!(detect_external_engine(Some("Codex-CLI/default"), "coder", None), Some(ExternalEngineKind::Codex));
    assert_eq!(detect_external_engine(None, "coder", Some("codex/gpt-6-sol#high")), Some(ExternalEngineKind::Codex));
    assert_eq!(detect_external_engine(None, "codex", None), Some(ExternalEngineKind::Codex));
    assert_eq!(detect_external_engine(Some("chatgpt/gpt-6-luna"), "codex", None), None, "native ChatGPT provider stays native");
}

#[test]
fn codex_model_args() {
    use crate::external_turn::engine_model_args as args;
    let codex = ExternalEngineKind::Codex;
    assert!(args(codex, Some("codex/default")).is_empty());
    assert_eq!(args(codex, Some("codex/gpt-6-luna")), ["-m", "gpt-6-luna"]);
    assert_eq!(args(codex, Some("codex/gpt-6-sol#xhigh")), ["-m", "gpt-6-sol", "-c", "model_reasoning_effort=\"xhigh\""]);
    assert_eq!(args(codex, Some("codex/default:low")), ["-c", "model_reasoning_effort=\"low\""]);
}

#[test]
fn codex_command_line() {
    let argv = |conv: Option<&str>| {
        let cmd = crate::external_turn::build_command(
            ExternalEngineKind::Codex,
            std::path::Path::new("codex"),
            std::path::Path::new("/tmp"),
            conv,
            Some("codex/gpt-6-luna#high"),
            SessionId::new(),
            None,
            true,
        );
        cmd.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    let fresh = argv(None);
    assert_eq!(fresh[0], "exec");
    assert_eq!(fresh[1], "--json");
    assert!(fresh.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()));
    assert_eq!(fresh.last().map(String::as_str), Some("-"), "prompt is read from stdin");

    let resumed = argv(Some("01a1f33f-1ad6-70c2-a368-0f9ddf0b88e5"));
    assert_eq!(&resumed[..3], ["exec", "resume", "01a1f33f-1ad6-70c2-a368-0f9ddf0b88e5"]);
    assert_eq!(encode_user_message(ExternalEngineKind::Codex, "hi"), "hi", "plain text, not NDJSON");
}

#[test]
fn login_command_quotes_paths_with_spaces_when_off_path() {
    assert_eq!(
        login_command_for_binary_os("claude", "auth login", std::path::Path::new("/usr/bin/claude"), true, false),
        "claude auth login"
    );
    assert_eq!(
        login_command_for_binary_os(
            "claude",
            "auth login",
            std::path::Path::new(r"C:\Users\My User\.local\bin\claude.exe"),
            false,
            true
        ),
        r#"& "C:\Users\My User\.local\bin\claude.exe" auth login"#
    );
    assert_eq!(
        login_command_for_binary_os(
            "claude",
            "auth login",
            std::path::Path::new("/Users/My User/.local/bin/claude"),
            false,
            false
        ),
        r#""/Users/My User/.local/bin/claude" auth login"#
    );
    assert_eq!(
        login_command_for_binary_os(
            "agy",
            "login",
            std::path::Path::new(r"C:\Users\alice\.local\bin\agy.exe"),
            false,
            true
        ),
        r#"C:\Users\alice\.local\bin\agy.exe login"#
    );
    assert_eq!(
        login_shell_label(r#"& "C:\Users\My User\.local\bin\claude.exe" auth login"#),
        "in PowerShell"
    );
    assert_eq!(login_shell_label("claude auth login"), "in a terminal");
}

#[test]
fn rewrite_external_error_replaces_claude_slash_login_hint() {
    let rewritten = rewrite_external_error(
        ExternalEngineKind::ClaudeCode,
        std::path::Path::new("/nonexistent/dir/claude"),
        "Please run /login".to_string(),
    );
    assert!(rewritten.contains("auth login"), "got: {rewritten}");
    assert!(!rewritten.contains("/login"), "got: {rewritten}");

    let unrelated = rewrite_external_error(
        ExternalEngineKind::ClaudeCode,
        std::path::Path::new("/nonexistent/dir/claude"),
        "network timeout".to_string(),
    );
    assert_eq!(unrelated, "network timeout");
}

#[test]
fn external_command_always_sets_caller_session_env() {
    let session_id = SessionId::new();
    let cmd = crate::external_turn::build_command(
        ExternalEngineKind::ClaudeCode,
        std::path::Path::new("claude"),
        std::path::Path::new("/tmp"),
        None,
        None,
        session_id,
        None,
        false,
    );
    let env_val = cmd
        .as_std()
        .get_envs()
        .find(|(k, _)| *k == mahcode_core::env_scrub::CALLER_SESSION_ENV)
        .and_then(|(_, v)| v)
        .map(|v| v.to_string_lossy().into_owned());
    assert_eq!(env_val.as_deref(), Some(session_id.to_string().as_str()));
}
