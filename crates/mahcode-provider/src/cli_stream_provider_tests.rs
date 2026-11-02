use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use mahcode_core::{Message, SessionId};
use tokio::process::Command;

use crate::cli_stream_provider::{CliStreamAdapter, CliStreamProvider};
use crate::error::ProviderError;
use crate::traits::LlmProvider;
use crate::types::{CompletionRequest, StreamChunk};

type CmdBuilder = Box<dyn Fn(&CompletionRequest) -> Command + Send + Sync>;
type StdinFormatter = Box<dyn Fn(&CompletionRequest) -> Option<String> + Send + Sync>;

struct MockAdapter {
    cmd_builder: CmdBuilder,
    stdin_formatter: StdinFormatter,
    stderr_called: Arc<AtomicBool>,
}

impl CliStreamAdapter for MockAdapter {
    fn provider_name(&self) -> &'static str {
        "mock-cli"
    }

    fn build_command(
        &self,
        req: &CompletionRequest,
    ) -> Result<tokio::process::Command, ProviderError> {
        Ok((self.cmd_builder)(req))
    }

    fn format_stdin(&self, req: &CompletionRequest) -> Result<Option<String>, ProviderError> {
        Ok((self.stdin_formatter)(req))
    }

    fn parse_stdout_line(&self, line: &str) -> Result<Vec<StreamChunk>, ProviderError> {
        if line == "[DONE]" {
            Ok(vec![StreamChunk::Done(Some("stop".into()))])
        } else if let Some(rest) = line.strip_prefix("CHUNK:") {
            Ok(vec![StreamChunk::Content(rest.to_string())])
        } else {
            Ok(vec![StreamChunk::Content(line.to_string())])
        }
    }

    fn handle_stderr_line(&self, _line: &str) {
        self.stderr_called.store(true, Ordering::SeqCst);
    }
}

fn test_req(content: &str) -> CompletionRequest {
    CompletionRequest::new(
        "test-model",
        vec![Message::user(SessionId::new(), content)],
    )
}

#[tokio::test]
async fn stream_yields_stdout_chunks_and_done() {
    let adapter = MockAdapter {
        cmd_builder: Box::new(|_| {
            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg("echo 'CHUNK:hello'; echo 'CHUNK:world'; echo '[DONE]'");
            cmd
        }),
        stdin_formatter: Box::new(|_| None),
        stderr_called: Arc::new(AtomicBool::new(false)),
    };

    let provider = CliStreamProvider::from_adapter(adapter);
    let mut stream = provider.stream(&test_req("hi")).await.expect("stream started");

    let mut chunks = Vec::new();
    while let Some(chunk) = stream.next().await {
        chunks.push(chunk.expect("chunk ok"));
    }

    assert_eq!(
        chunks,
        vec![
            StreamChunk::Content("hello".into()),
            StreamChunk::Content("world".into()),
            StreamChunk::Done(Some("stop".into())),
        ]
    );
}

#[tokio::test]
async fn stream_pipes_stdin_to_child() {
    let adapter = MockAdapter {
        cmd_builder: Box::new(|_| {
            Command::new("cat")
        }),
        stdin_formatter: Box::new(|_| Some("CHUNK:line1\nCHUNK:line2\n[DONE]\n".into())),
        stderr_called: Arc::new(AtomicBool::new(false)),
    };

    let provider = CliStreamProvider::from_adapter(adapter);
    let mut stream = provider.stream(&test_req("hi")).await.expect("stream started");

    let mut chunks = Vec::new();
    while let Some(chunk) = stream.next().await {
        chunks.push(chunk.expect("chunk ok"));
    }

    assert_eq!(
        chunks,
        vec![
            StreamChunk::Content("line1".into()),
            StreamChunk::Content("line2".into()),
            StreamChunk::Done(Some("stop".into())),
        ]
    );
}

#[tokio::test]
async fn stream_returns_error_on_non_zero_exit_without_done() {
    let stderr_flag = Arc::new(AtomicBool::new(false));
    let adapter = MockAdapter {
        cmd_builder: Box::new(|_| {
            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg("echo 'something broke' >&2; exit 42");
            cmd
        }),
        stdin_formatter: Box::new(|_| None),
        stderr_called: Arc::clone(&stderr_flag),
    };

    let provider = CliStreamProvider::from_adapter(adapter);
    let mut stream = provider.stream(&test_req("fail")).await.expect("stream started");

    let mut result_err = None;
    while let Some(chunk_res) = stream.next().await {
        if let Err(err) = chunk_res {
            result_err = Some(err);
            break;
        }
    }

    let err = result_err.expect("expected non-zero exit to return an error");
    match err {
        ProviderError::RemoteApi(msg) => {
            assert!(msg.contains("42"), "expected exit status 42 in error message: {msg}");
            assert!(
                msg.contains("something broke"),
                "expected stderr detail in error message: {msg}"
            );
        }
        other => panic!("expected RemoteApi error, got: {other:?}"),
    }
}

#[tokio::test]
async fn stream_terminates_child_on_drop() {
    let pid_file = tempfile::NamedTempFile::new().unwrap().into_temp_path();
    let pid_path = pid_file.to_str().unwrap().to_string();

    let adapter = MockAdapter {
        cmd_builder: Box::new(move |_| {
            let mut cmd = Command::new("sh");
            // Write subshell PID to file and sleep
            cmd.arg("-c").arg(format!("echo $$ > '{}'; exec sleep 60", pid_path));
            cmd
        }),
        stdin_formatter: Box::new(|_| None),
        stderr_called: Arc::new(AtomicBool::new(false)),
    };

    let provider = CliStreamProvider::from_adapter(adapter);
    let stream = provider.stream(&test_req("cancel")).await.expect("stream started");

    // Wait for the PID file to be written
    let mut pid: Option<i32> = None;
    for _ in 0..50 {
        if let Ok(content) = std::fs::read_to_string(&pid_file) {
            let trimmed = content.trim();
            if let Ok(p) = trimmed.parse::<i32>() {
                pid = Some(p);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let pid = pid.expect("process should have written pid");

    // Process should be alive right now
    let status_before = std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status();
    assert!(
        status_before.is_ok_and(|s| s.success()),
        "process should be alive before stream drop"
    );

    // Drop the stream
    drop(stream);

    // Wait for kill_on_drop to terminate process
    let mut terminated = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let status_after = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status();
        if status_after.is_err() || !status_after.unwrap().success() {
            terminated = true;
            break;
        }
    }

    assert!(terminated, "process {pid} should have been terminated after stream drop");
}
