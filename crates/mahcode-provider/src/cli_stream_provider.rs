//! Generic CLI subprocess streaming provider abstraction.
//!
//! [`CliStreamProvider`] turns any CLI tool capable of streaming NDJSON or
//! line-delimited events via standard I/O into a full [`LlmProvider`].
//! Providers implement the [`CliStreamAdapter`] trait to configure command
//! execution, format request inputs, and parse stdout/stderr lines into
//! [`StreamChunk`]s.

use std::process::Stdio;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::Mutex;
use tracing::{debug, warn};

use crate::error::ProviderError;
use crate::traits::{BoxStreamChunk, LlmProvider};
use crate::types::{CompletionRequest, StreamChunk};

/// Adapter interface that customizes how a CLI binary is invoked and parsed.
pub trait CliStreamAdapter: Send + Sync {
    /// Human-readable provider name, e.g. `"antigravity"`.
    fn provider_name(&self) -> &'static str;

    /// Build the command and command-line arguments to execute for `req`.
    fn build_command(
        &self,
        req: &CompletionRequest,
    ) -> Result<tokio::process::Command, ProviderError>;

    /// Generate data to be written to the child process's standard input.
    ///
    /// Return `Ok(None)` if no standard input should be piped.
    fn format_stdin(&self, req: &CompletionRequest) -> Result<Option<String>, ProviderError>;

    /// Parse a single line from the child process's standard output into stream chunks.
    fn parse_stdout_line(&self, line: &str) -> Result<Vec<StreamChunk>, ProviderError>;

    /// Optional hook to handle or inspect a single line emitted to standard error.
    fn handle_stderr_line(&self, _line: &str) {}
}

/// A generic [`LlmProvider`] backed by a spawned CLI subprocess.
///
/// Handles subprocess lifecycle, asynchronous stdin piping, line-buffered
/// stdout streaming, stderr draining, and clean process termination on drop.
pub struct CliStreamProvider<A: CliStreamAdapter> {
    adapter: Arc<A>,
}

impl<A: CliStreamAdapter> CliStreamProvider<A> {
    /// Create a new CLI stream provider wrapping `adapter`.
    pub fn from_adapter(adapter: A) -> Self {
        Self {
            adapter: Arc::new(adapter),
        }
    }

    /// Create a new CLI stream provider wrapping an existing shared `adapter`.
    pub fn with_adapter(adapter: Arc<A>) -> Self {
        Self { adapter }
    }

    /// Reference to the underlying adapter.
    pub fn adapter(&self) -> &A {
        &self.adapter
    }
}

impl<A: CliStreamAdapter> Clone for CliStreamProvider<A> {
    fn clone(&self) -> Self {
        Self {
            adapter: Arc::clone(&self.adapter),
        }
    }
}

#[async_trait]
impl<A: CliStreamAdapter + 'static> LlmProvider for CliStreamProvider<A> {
    fn provider_name(&self) -> &'static str {
        self.adapter.provider_name()
    }

    async fn stream(
        &self,
        req: &CompletionRequest,
    ) -> Result<BoxStreamChunk, ProviderError> {
        let mut cmd = self.adapter.build_command(req)?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn()?;

        let stdin_payload = self.adapter.format_stdin(req)?;
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(payload) = stdin_payload {
                tokio::spawn(async move {
                    use tokio::io::AsyncWriteExt;
                    if let Err(e) = stdin.write_all(payload.as_bytes()).await {
                        debug!(error = %e, "failed writing to CLI child stdin");
                    }
                    let _ = stdin.shutdown().await;
                });
            }
        }

        let stderr = child.stderr.take();
        let adapter_for_stderr = Arc::clone(&self.adapter);
        let captured_stderr = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured_stderr_clone = Arc::clone(&captured_stderr);

        let mut stderr_handle = stderr.map(|stderr| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    adapter_for_stderr.handle_stderr_line(&line);
                    let mut buf = captured_stderr_clone.lock().await;
                    if buf.len() < 50 {
                        buf.push(line);
                    }
                }
            })
        });

        let stdout = child.stdout.take().ok_or_else(|| {
            ProviderError::Other("failed to capture stdout from child process".into())
        })?;

        let adapter = Arc::clone(&self.adapter);

        let stream = async_stream::try_stream! {
            let mut reader = BufReader::new(stdout).lines();
            let mut emitted_done = false;

            while let Some(line) = reader.next_line().await? {
                let chunks = adapter.parse_stdout_line(&line)?;
                for chunk in chunks {
                    if chunk.is_done() {
                        emitted_done = true;
                    }
                    yield chunk;
                }
            }

            let status = child.wait().await?;
            if let Some(handle) = stderr_handle.take() {
                let _ = handle.await;
            }
            if !status.success() && !emitted_done {
                let err_lines = captured_stderr.lock().await;
                let details = if err_lines.is_empty() {
                    format!("CLI process exited with non-zero status: {status}")
                } else {
                    format!(
                        "CLI process exited with non-zero status {status}: {}",
                        err_lines.join("\n")
                    )
                };
                warn!(%details, "CLI stream provider execution failed");
                Err(ProviderError::RemoteApi(details))?;
            } else if !emitted_done {
                yield StreamChunk::Done(None);
            }
        };

        Ok(Box::pin(stream) as BoxStreamChunk)
    }
}
