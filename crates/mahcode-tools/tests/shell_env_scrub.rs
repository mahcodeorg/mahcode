//! Integration test: the shell tool must not leak daemon secrets.
//!
//! Lives in its own test binary because it mutates the process environment;
//! everything runs inside a single `#[tokio::test]` so no other test in this
//! process can observe the mutated variables concurrently.

use mahcode_core::tool::AsyncTool;
use mahcode_core::{MessageId, SessionId, ToolContext};
use mahcode_tools::ShellTool;
use serde_json::json;

async fn run(command: &str) -> String {
    let workspace = std::env::temp_dir();
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace);
    ShellTool
        .execute(&ctx, "env-scrub", json!({ "command": command }))
        .await
        .expect("shell executes")
        .output
}

#[tokio::test]
async fn shell_tool_scrubs_sensitive_env() {
    // SAFETY: this test binary contains a single test, so no other thread
    // reads or writes the environment concurrently.
    unsafe {
        std::env::set_var("MAHCODE_API_TOKEN", "leaked-daemon-token");
        std::env::set_var("WIRELLM_API_KEY", "leaked-wirellm");
        std::env::set_var("SCRUBTEST_API_KEY", "leaked-generic");
        std::env::set_var("SCRUBTEST_EXPOSED_API_KEY", "deliberately-exposed");
        std::env::set_var("SCRUBTEST_PLAIN", "visible");
        std::env::set_var("MAHCODE_TOOL_ENV_PASSTHROUGH", "scrubtest_exposed_api_key");
    }

    let output = run("printenv MAHCODE_API_TOKEN; echo \"rc=$?\"").await;
    assert_eq!(output.trim(), "rc=1", "token leaked: {output}");

    let output = run("env").await;
    assert!(!output.contains("leaked-"), "secret leaked: {output}");
    assert!(output.contains("SCRUBTEST_PLAIN=visible"));
    assert!(output.contains("SCRUBTEST_EXPOSED_API_KEY=deliberately-exposed"));
    assert!(output.contains("PATH="), "PATH must survive: {output}");
}
