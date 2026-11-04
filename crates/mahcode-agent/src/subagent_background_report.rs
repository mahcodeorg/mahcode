use std::sync::Arc;
use std::time::Duration;

use mahcode_core::{EventBus, SessionId, SessionStatus, SystemEvent};
use tracing::warn;

use super::{BackgroundSubagentResult, BackgroundSubagentResultSink};

pub(super) async fn persist_background_completion(
    sink: Arc<dyn BackgroundSubagentResultSink>,
    event_bus: EventBus,
    parent_session_id: SessionId,
    child_session_id: SessionId,
    agent: String,
    success: bool,
    summary: String,
) {
    let report = BackgroundSubagentResult {
        parent_session_id,
        child_session_id,
        agent,
        success,
        summary,
    };
    let mut retry_delay = Duration::from_millis(200);
    let mut notified_parent = false;
    loop {
        match sink.store(report.clone()) {
            Ok(()) => break,
            Err(error) => {
                warn!(
                    %parent_session_id,
                    %child_session_id,
                    %error,
                    "retrying background subagent report persistence",
                );
                if !notified_parent {
                    let _ = event_bus.publish(SystemEvent::ErrorOccurred {
                        session_id: Some(parent_session_id),
                        message: "A background subagent finished, but its report could not be saved for later delivery.".to_string(),
                    });
                    notified_parent = true;
                }
                tokio::time::sleep(retry_delay).await;
                retry_delay = (retry_delay * 2).min(Duration::from_secs(30));
            }
        }
    }

    // The database sink writes report and status atomically. Other sinks still
    // receive the report first, preventing API observers from seeing a
    // terminal child before its parent can react to the durable result.
    let status = if report.success {
        SessionStatus::Completed
    } else {
        SessionStatus::Faulted
    };
    if let Err(error) = sink.complete_child_session(child_session_id, status) {
        warn!(
            %parent_session_id,
            %child_session_id,
            %error,
            "failed to persist background subagent completion status",
        );
    }
}
