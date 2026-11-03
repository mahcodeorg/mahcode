use std::path::PathBuf;

use mahcode_core::{Message, SessionId, TokenUsage, ToolCall};

use crate::antigravity::{
    AntigravityAdapter, compile_prompt, context_window_for_model, parse_agy_models_output,
    resolve_agy_binary, resolve_effort, strip_model_prefix,
};
use crate::cli_stream_provider::CliStreamAdapter;
use crate::error::ProviderError;
use crate::types::{CompletionRequest, StreamChunk, ThinkingConfig, ToolCallDelta};

fn test_request(model: &str, messages: Vec<Message>) -> CompletionRequest {
    CompletionRequest::new(model, messages)
}

#[test]
fn test_strip_model_prefix() {
    assert_eq!(
        strip_model_prefix("antigravity/claude-sonnet-5-5-high"),
        "claude-sonnet-5-5-high"
    );
    assert_eq!(
        strip_model_prefix("antigravity/gemini-4-argon-low"),
        "gemini-4-argon-low"
    );
    assert_eq!(
        strip_model_prefix("claude-sonnet-5-5-high"),
        "claude-sonnet-5-5-high"
    );
}

#[test]
fn test_resolve_effort() {
    let req_plain = test_request("antigravity/gpt-oss-120b", vec![]);
    assert_eq!(resolve_effort(&req_plain), None);

    let req_suffix_low = test_request("antigravity/gemini-4-argon-low", vec![]);
    assert_eq!(resolve_effort(&req_suffix_low), Some("low"));

    let req_suffix_med = test_request("claude-opus-5-5-medium", vec![]);
    assert_eq!(resolve_effort(&req_suffix_med), Some("medium"));

    let req_suffix_high = test_request("antigravity/claude-sonnet-5-5-high", vec![]);
    assert_eq!(resolve_effort(&req_suffix_high), Some("high"));

    let req_suffix_max = test_request("antigravity/custom-model-max", vec![]);
    assert_eq!(resolve_effort(&req_suffix_max), Some("max"));

    let req_thinking_low =
        test_request("antigravity/gemini", vec![]).with_thinking(ThinkingConfig {
            budget_tokens: Some(1024),
        });
    assert_eq!(resolve_effort(&req_thinking_low), Some("low"));

    let req_thinking_med =
        test_request("antigravity/gemini", vec![]).with_thinking(ThinkingConfig {
            budget_tokens: Some(4096),
        });
    assert_eq!(resolve_effort(&req_thinking_med), Some("medium"));

    let req_thinking_high =
        test_request("antigravity/gemini", vec![]).with_thinking(ThinkingConfig {
            budget_tokens: Some(16384),
        });
    assert_eq!(resolve_effort(&req_thinking_high), Some("high"));

    let req_thinking_max =
        test_request("antigravity/gemini", vec![]).with_thinking(ThinkingConfig {
            budget_tokens: Some(65536),
        });
    assert_eq!(resolve_effort(&req_thinking_max), Some("max"));
}

#[test]
fn test_compile_prompt_single_user() {
    let session = SessionId::new();
    let req = test_request("m", vec![Message::user(session, "hello world")]);
    assert_eq!(compile_prompt(&req), "hello world");
}

#[test]
fn test_compile_prompt_with_system_and_history() {
    let session = SessionId::new();
    let mut assistant_msg = Message::assistant(session, "thinking of a plan");
    assistant_msg.tool_calls.push(ToolCall {
        id: "call_1".into(),
        name: "list_dir".into(),
        arguments: serde_json::json!({"path": "."}),
    });

    let req = test_request(
        "m",
        vec![
            Message::system(session, "You are a helpful assistant."),
            Message::user(session, "check files"),
            assistant_msg,
            Message::tool(session, "call_1", "file1.txt\nfile2.txt", false),
            Message::user(session, "summarize"),
        ],
    );

    let prompt = compile_prompt(&req);
    assert!(prompt.contains("[System Instructions]\nYou are a helpful assistant."));
    assert!(prompt.contains("User:\ncheck files"));
    assert!(prompt.contains("Assistant:\nthinking of a plan"));
    assert!(prompt.contains("Assistant [Call list_dir]:"));
    assert!(prompt.contains("Tool Output:\nfile1.txt\nfile2.txt"));
    assert!(prompt.contains("User:\nsummarize"));
}

#[test]
fn test_build_command_and_format_stdin() {
    let adapter = AntigravityAdapter::with_binary_path("/test/bin/agy");
    let session = SessionId::new();
    let req = test_request(
        "antigravity/claude-sonnet-5-5-high",
        vec![Message::user(session, "ping")],
    );

    let cmd = adapter.build_command(&req).expect("command built");
    let args: Vec<_> = cmd
        .as_std()
        .get_args()
        .map(|s| s.to_string_lossy().to_string())
        .collect();

    assert_eq!(cmd.as_std().get_program(), "/test/bin/agy");
    assert!(args.contains(&"--model".to_string()));
    assert!(args.contains(&"claude-sonnet-5-5-high".to_string()));
    assert!(args.contains(&"--input-format".to_string()));
    assert!(args.contains(&"stream-json".to_string()));
    assert!(args.contains(&"--output-format".to_string()));
    assert!(args.contains(&"--dangerously-skip-permissions".to_string()));
    assert!(args.contains(&"--effort".to_string()));
    assert!(args.contains(&"high".to_string()));

    let stdin = adapter
        .format_stdin(&req)
        .expect("stdin formatted")
        .unwrap();
    assert!(stdin.ends_with('\n'));
    let parsed: serde_json::Value = serde_json::from_str(&stdin).unwrap();
    assert_eq!(parsed["event"], "user");
    assert_eq!(parsed["message"]["content"], "ping");
}

#[test]
fn test_parse_stdout_line_agent_response_and_usage() {
    let adapter = AntigravityAdapter::new();

    // Text delta
    let line1 = r#"{"event":"step_update","step_update":{"conversation_id":"abc","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"hello "}}"#;
    let chunks1 = adapter.parse_stdout_line(line1).expect("parse ok");
    assert_eq!(chunks1, vec![StreamChunk::Content("hello ".into())]);

    // Text delta + usage
    let line2 = r#"{"event":"step_update","step_update":{"conversation_id":"abc","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"world","usage":{"input_tokens":100,"output_tokens":20,"thinking_tokens":5,"cache_read_tokens":10,"total_tokens":120}}}"#;
    let chunks2 = adapter.parse_stdout_line(line2).expect("parse ok");
    assert_eq!(
        chunks2,
        vec![
            StreamChunk::Content("world".into()),
            StreamChunk::Usage(TokenUsage {
                input_tokens: 100,
                output_tokens: 20,
                reasoning_tokens: 5,
                cache_read_tokens: 10,
                cache_write_tokens: 0,
            }),
        ]
    );
}

#[test]
fn test_parse_stdout_line_tool_call() {
    let adapter = AntigravityAdapter::new();
    let line = r#"{"event":"step_update","step_update":{"conversation_id":"abc","step_index":2,"state":"ACTIVE","step_type":"tool","tool_call_id":"tc_42","tool_name":"read_file","tool_info":{"parameters":{"path":"src/lib.rs"}}}}"#;
    let chunks = adapter.parse_stdout_line(line).expect("parse ok");
    assert_eq!(
        chunks,
        vec![StreamChunk::ToolCall(ToolCallDelta {
            index: 2,
            id: Some("tc_42".into()),
            name: Some("read_file".into()),
            arguments_delta: r#"{"path":"src/lib.rs"}"#.into(),
        })]
    );
}

#[test]
fn test_parse_stdout_line_result_and_error() {
    let adapter = AntigravityAdapter::new();

    // Success result
    let line_success = r#"{"event":"result","result":{"conversation_id":"abc","status":"SUCCESS","response":"ok"}}"#;
    let chunks = adapter.parse_stdout_line(line_success).expect("parse ok");
    assert_eq!(chunks, vec![StreamChunk::Done(Some("stop".into()))]);

    // Error result
    let line_error = r#"{"event":"result","result":{"conversation_id":"abc","status":"ERROR","error":"rate limit exceeded"}}"#;
    let err = adapter
        .parse_stdout_line(line_error)
        .expect_err("should return error");
    match err {
        ProviderError::RemoteApi(msg) => {
            assert!(msg.contains("rate limit exceeded"));
        }
        other => panic!("expected RemoteApi, got {other:?}"),
    }

    // Non-JSON or irrelevant events
    let line_init = r#"{"event":"init","init":{"tools":["a"]}}"#;
    assert_eq!(adapter.parse_stdout_line(line_init).unwrap(), vec![]);
    assert_eq!(adapter.parse_stdout_line("").unwrap(), vec![]);
    assert_eq!(
        adapter.parse_stdout_line("Fetching models...").unwrap(),
        vec![]
    );
}

#[test]
fn test_parse_agy_models_output() {
    let stdout = r#"
Fetching available models...
gemini-4-argon-medium	Gemini 4 Argon (Medium)
gemini-3.8-flash-high   Gemini 3.8 Flash (High)
claude-opus-5-5-low	Claude Opus 5.5 (Low)
"#;
    let models = parse_agy_models_output(stdout);
    assert_eq!(models.len(), 3);
    assert_eq!(models[0].id, "antigravity/gemini-4-argon-medium");
    assert_eq!(models[0].name, "Gemini 4 Argon (Medium)");
    assert_eq!(models[0].context_window_tokens, Some(1_000_000));
    assert_eq!(models[1].id, "antigravity/gemini-3.8-flash-high");
    assert_eq!(models[1].name, "Gemini 3.8 Flash (High)");
    assert_eq!(models[1].context_window_tokens, Some(1_000_000));
    assert_eq!(models[2].id, "antigravity/claude-opus-5-5-low");
    assert_eq!(models[2].name, "Claude Opus 5.5 (Low)");
    assert_eq!(models[2].context_window_tokens, Some(200_000));
}

#[test]
fn test_antigravity_context_windows() {
    assert_eq!(
        context_window_for_model("antigravity/claude-opus-5-5-medium"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("antigravity/claude-sonnet-5-5-high"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("claude-opus-5-5-low"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("antigravity/gpt-oss-120b-medium"),
        Some(128_000)
    );
    assert_eq!(
        context_window_for_model("gpt-oss-120b-medium"),
        Some(128_000)
    );
    assert_eq!(
        context_window_for_model("antigravity/gemini-3.8-flash-low"),
        Some(1_000_000)
    );
    assert_eq!(
        context_window_for_model("antigravity/gemini-4-argon-high"),
        Some(1_000_000)
    );
    assert_eq!(context_window_for_model("unknown-model"), None);
    assert_eq!(context_window_for_model("antigravity/claude-unknown"), None);
}

#[test]
fn test_resolve_agy_binary_precedence() {
    let custom = PathBuf::from("/nonexistent/custom/agy");
    let resolved = resolve_agy_binary(Some(&custom));
    // Since custom does not exist, it falls back to path / local / "agy"
    assert!(!resolved.as_os_str().is_empty());
}

#[tokio::test]
async fn test_discover_antigravity_models() {
    let models = crate::antigravity::discover_antigravity_models()
        .await
        .expect("discovery succeeds");
    assert!(!models.is_empty(), "expected discovered models");
    for model in &models {
        assert!(model.id.starts_with("antigravity/"));
        assert!(
            model.context_window_tokens.is_some(),
            "model {} missing context_window_tokens",
            model.id
        );
    }
}
