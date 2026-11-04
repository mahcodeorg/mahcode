use std::path::{Path, PathBuf};

use mahcode_core::{Message, SessionId, ToolCall};

use super::*;
use crate::opencode_free::{
    OpencodeFreeAdapter, compile_prompt, context_window_for_model, discover_opencode_free_models,
    friendly_name_for_opencode_model, is_opencode_free_model, parse_opencode_models_output,
    parse_opencode_stdout_line, resolve_opencode_binary,
};
use crate::types::ToolCallDelta;

#[test]
fn test_resolve_opencode_binary_custom_override() {
    let custom = Path::new("/bin/sh");
    let resolved = resolve_opencode_binary(Some(custom));
    assert_eq!(resolved, PathBuf::from("/bin/sh"));
}

#[test]
fn test_resolve_opencode_binary_nonexistent_custom_falls_back() {
    let custom = Path::new("/nonexistent/binary/path/xyz");
    let resolved = resolve_opencode_binary(Some(custom));
    assert_ne!(resolved, PathBuf::from("/nonexistent/binary/path/xyz"));
}

#[test]
fn test_compile_prompt_single_user_message() {
    let session = SessionId::new();
    let req = CompletionRequest::new(
        "opencode/big-pickle",
        vec![Message::user(session, "Hello from mahcode")],
    );
    let prompt = compile_prompt(&req);
    assert_eq!(prompt, "Hello from mahcode");
}

#[test]
fn test_compile_prompt_does_not_inject_artificial_directives() {
    let session = SessionId::new();
    let req = CompletionRequest::new(
        "opencode/big-pickle",
        vec![Message::user(session, "Build a subagent")],
    );
    let prompt = compile_prompt(&req);
    assert_eq!(prompt, "Build a subagent");
    assert!(!prompt.contains("CRITICAL SYSTEM DIRECTIVE"));
    assert!(!prompt.contains("You are mahcode"));
}

#[test]
fn test_compile_prompt_multi_turn_with_system_and_tool() {
    let session = SessionId::new();
    let mut assistant_msg = Message::assistant(session, "Running tool");
    assistant_msg.tool_calls.push(ToolCall {
        id: "call_1".into(),
        name: "ls".into(),
        arguments: serde_json::json!({}),
    });

    let req = CompletionRequest::new(
        "opencode/big-pickle",
        vec![
            Message::system(session, "You are a helpful assistant."),
            Message::user(session, "List files"),
            assistant_msg,
            Message::tool(session, "call_1", "file1.txt\nfile2.txt", false),
        ],
    );

    let prompt = compile_prompt(&req);
    assert!(prompt.contains("[System Instructions]\nYou are a helpful assistant."));
    assert!(prompt.contains("User:\nList files"));
    assert!(prompt.contains("Assistant:\nRunning tool"));
    assert!(prompt.contains("Assistant [Call ls]: {}"));
    assert!(prompt.contains("Tool Output:\nfile1.txt\nfile2.txt"));
    assert!(!prompt.contains("CRITICAL SYSTEM DIRECTIVE"));
}

#[test]
fn test_adapter_provider_name_and_defaults() {
    let adapter = OpencodeFreeAdapter::with_binary_path("/tmp/opencode");
    assert_eq!(adapter.provider_name(), "opencode-free");
    assert_eq!(adapter.binary_path(), Path::new("/tmp/opencode"));

    let default_adapter = OpencodeFreeAdapter::default();
    assert_eq!(default_adapter.provider_name(), "opencode-free");
}

#[test]
fn test_build_command_arguments() {
    let adapter = OpencodeFreeAdapter::with_binary_path("/usr/local/bin/opencode");
    let session = SessionId::new();
    let req = CompletionRequest::new("opencode/big-pickle", vec![Message::user(session, "ping")]);
    let cmd = adapter.build_command(&req).expect("build command");

    let std_cmd = cmd.as_std();
    let program = std_cmd.get_program();
    assert_eq!(program, "/usr/local/bin/opencode");

    let args: Vec<&str> = std_cmd.get_args().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(
        args,
        vec![
            "run",
            "--model",
            "opencode/big-pickle",
            "--format",
            "json",
            "--thinking",
            "--auto"
        ]
    );
}

#[test]
fn test_build_command_adds_opencode_prefix_if_bare() {
    let adapter = OpencodeFreeAdapter::with_binary_path("/usr/local/bin/opencode");
    let session = SessionId::new();
    let req = CompletionRequest::new("big-pickle", vec![Message::user(session, "ping")]);
    let cmd = adapter.build_command(&req).expect("build command");

    let std_cmd = cmd.as_std();
    let args: Vec<&str> = std_cmd.get_args().map(|s| s.to_str().unwrap()).collect();
    assert_eq!(args[1], "--model");
    assert_eq!(args[2], "opencode/big-pickle");
}

#[test]
fn test_format_stdin() {
    let adapter = OpencodeFreeAdapter::new();
    let session = SessionId::new();
    let req = CompletionRequest::new(
        "opencode/big-pickle",
        vec![Message::user(session, "test prompt")],
    );
    let stdin = adapter.format_stdin(&req).expect("stdin").expect("payload");
    assert_eq!(stdin, "test prompt");
}

#[test]
fn test_parse_stdout_line_tool_use() {
    let line = r#"{"type":"tool_use","part":{"tool":"read","callID":"call_read_1","input":{"path":"src/main.rs"}}}"#;
    let chunks = parse_opencode_stdout_line(line).expect("parse line");
    assert_eq!(
        chunks,
        vec![StreamChunk::ToolCall(ToolCallDelta {
            index: 0,
            id: Some("call_read_1".into()),
            name: Some("read".into()),
            arguments_delta: r#"{"path":"src/main.rs"}"#.into(),
        })]
    );

    let alt_line = r#"{"type":"tool_use","part":{"name":"write","id":"call_write_2","arguments":{"content":"hi"}}}"#;
    let alt_chunks = parse_opencode_stdout_line(alt_line).expect("parse line");
    assert_eq!(
        alt_chunks,
        vec![StreamChunk::ToolCall(ToolCallDelta {
            index: 0,
            id: Some("call_write_2".into()),
            name: Some("write".into()),
            arguments_delta: r#"{"content":"hi"}"#.into(),
        })]
    );
}

#[test]
fn test_parse_stdout_line_text() {
    let line = r#"{"type":"text","part":{"text":"Hello world!","type":"text"}}"#;
    let chunks = parse_opencode_stdout_line(line).expect("parse line");
    assert_eq!(chunks, vec![StreamChunk::Content("Hello world!".into())]);

    let fallback_line = r#"{"type":"text","text":"Legacy hello"}"#;
    let fallback_chunks = parse_opencode_stdout_line(fallback_line).expect("parse line");
    assert_eq!(
        fallback_chunks,
        vec![StreamChunk::Content("Legacy hello".into())]
    );
}

#[test]
fn test_parse_stdout_line_reasoning() {
    let line = r#"{"type":"reasoning","part":{"text":"Thinking about 2+2=4","type":"reasoning"}}"#;
    let chunks = parse_opencode_stdout_line(line).expect("parse line");
    assert_eq!(
        chunks,
        vec![StreamChunk::Thinking("Thinking about 2+2=4".into())]
    );
}

#[test]
fn test_parse_stdout_line_step_start_and_empty() {
    let line = r#"{"type":"step_start","timestamp":1793645802851,"sessionID":"ses_123"}"#;
    let chunks = parse_opencode_stdout_line(line).expect("parse line");
    assert!(chunks.is_empty());

    let empty = parse_opencode_stdout_line("   \n").expect("empty");
    assert!(empty.is_empty());

    let non_json = parse_opencode_stdout_line("Some banner text").expect("non json");
    assert!(non_json.is_empty());
}

#[test]
fn test_parse_stdout_line_step_finish_usage() {
    let line = r#"{"type":"step_finish","part":{"tokens":{"input":10,"output":25,"reasoning":5,"cache":{"read":2}}}}"#;
    let chunks = parse_opencode_stdout_line(line).expect("parse line");
    assert_eq!(chunks.len(), 1);
    match &chunks[0] {
        StreamChunk::Usage(usage) => {
            assert_eq!(usage.input_tokens, 10);
            assert_eq!(usage.output_tokens, 25);
            assert_eq!(usage.reasoning_tokens, 5);
            assert_eq!(usage.cache_read_tokens, 2);
        }
        other => panic!("expected usage chunk, got {other:?}"),
    }
}

#[test]
fn test_parse_stdout_line_error() {
    let line = r#"{"type":"error","error":{"type":"provider.no-route","message":"Model unavailable: opencode/xyz"}}"#;
    let err = parse_opencode_stdout_line(line).expect_err("expected error");
    match err {
        ProviderError::RemoteApi(msg) => {
            assert!(msg.contains("Model unavailable: opencode/xyz"));
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
}

#[test]
fn test_is_opencode_free_model() {
    assert!(is_opencode_free_model("opencode/big-pickle"));
    assert!(is_opencode_free_model("opencode/deepseek-v4.1-flash-free"));
    assert!(is_opencode_free_model("opencode/beam-free"));
    assert!(is_opencode_free_model("opencode/custom-free"));

    // Excluded models
    assert!(!is_opencode_free_model("opencode-go/beam-free"));
    assert!(!is_opencode_free_model("opencode-go/deepseek-v4-pro"));
    assert!(!is_opencode_free_model("opencode/claude-opus-5-5"));
    assert!(!is_opencode_free_model("deepseek/deepseek-chat"));
    assert!(!is_opencode_free_model("antigravity/gemini-4-argon"));
}

#[test]
fn test_friendly_name_for_opencode_model() {
    assert_eq!(
        friendly_name_for_opencode_model("opencode/big-pickle"),
        "Big Pickle (Free)"
    );
    assert_eq!(
        friendly_name_for_opencode_model("opencode/deepseek-v4.1-flash-free"),
        "DeepSeek V4.1 Flash Free"
    );
    assert_eq!(
        friendly_name_for_opencode_model("opencode/custom-test-free"),
        "Custom Test Free"
    );
}

#[test]
fn test_parse_opencode_models_output() {
    let sample = r#"
deepseek/deepseek-chat
opencode-go/beam-free
opencode-go/deepseek-v4.1-flash
opencode/beam-free
opencode/big-pickle
opencode/claude-opus-5-5
opencode/deepseek-v4.1-flash-free
opencode/nemotron-3.5-lightning-free
unorouter/gpt-5.5
"#;

    let discovered = parse_opencode_models_output(sample);
    let ids: Vec<&str> = discovered.iter().map(|m| m.id.as_str()).collect();

    assert_eq!(
        ids,
        vec![
            "opencode/beam-free",
            "opencode/big-pickle",
            "opencode/deepseek-v4.1-flash-free",
            "opencode/nemotron-3.5-lightning-free",
        ]
    );

    for m in &discovered {
        assert_eq!(m.base_url, "cli://opencode");
        assert!(!m.name.is_empty());
    }
    assert_eq!(discovered[0].context_window_tokens, Some(1_048_576));
    assert_eq!(discovered[1].context_window_tokens, Some(200_000));
    assert_eq!(discovered[2].context_window_tokens, Some(200_000));
    assert_eq!(discovered[3].context_window_tokens, Some(262_144));
}

#[test]
fn test_opencode_free_context_windows() {
    assert_eq!(
        context_window_for_model("opencode/big-pickle"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("opencode/deepseek-v4.1-flash-free"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("opencode/glm-5.3-flash-free"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("opencode/mimo-v2.6-flash-free"),
        Some(200_000)
    );
    assert_eq!(
        context_window_for_model("opencode/flint-40b-free"),
        Some(262_144)
    );
    assert_eq!(
        context_window_for_model("opencode/nemotron-3.5-lightning-free"),
        Some(262_144)
    );
    assert_eq!(
        context_window_for_model("opencode/beam-free"),
        Some(1_048_576)
    );
    assert_eq!(
        context_window_for_model("opencode/nemotron-3.5-super-vl-free"),
        Some(1_048_576)
    );
    // Stripping prefix fallback
    assert_eq!(context_window_for_model("big-pickle"), Some(200_000));
    assert_eq!(context_window_for_model("unknown-model"), None);
    assert_eq!(context_window_for_model("opencode/new-unknown-free"), None);
}

#[tokio::test]
async fn test_discover_opencode_free_models_context_window() {
    let models = discover_opencode_free_models().await.expect("discovery");
    assert!(!models.is_empty());
    for m in &models {
        if let Some(expected) = context_window_for_model(&m.id) {
            assert_eq!(
                m.context_window_tokens,
                Some(expected),
                "known model {} should keep its static context window",
                m.id
            );
        }
    }
}

#[test]
fn test_provider_constructors() {
    let p1 = OpencodeFreeProvider::new();
    assert_eq!(p1.adapter().provider_name(), "opencode-free");

    let p2 = OpencodeFreeProvider::with_binary_path("/tmp/test-bin");
    assert_eq!(p2.adapter().binary_path(), Path::new("/tmp/test-bin"));
}
