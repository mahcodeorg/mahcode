//! Hand off to a new session: the preselection rules (`handoffPreset.ts`), what the daemon
//! says about a run (`dispatch_handoff.rs`), and the HTTP calls.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde::Deserialize;

use super::api::{Client, error_message, query};
use super::compaction::SummaryProgressSnapshot;
use super::overview::types::Session;

/// How long one hand off may take (the web's `MODEL_ACTION_TIMEOUT_MS`, plus slack).
const STREAM_TIMEOUT: Duration = Duration::from_secs(1210);

/// Models of command-line agents, which never write a hand off.
pub fn is_external_cli_model(id: &str) -> bool {
    let lower = id.to_lowercase();
    [
        "claude-code/",
        "claude-cli/",
        "antigravity/",
        "agy/",
        "codex/",
        "codex-cli/",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

/// `GET /api/handoff/model`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HandoffPreference {
    pub model: Option<String>,
    /// `private` when the chat asked about uses the Private utility model.
    pub section: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetSection {
    General,
    Private,
    /// The daemon could not say: it may be a Private chat.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub section: PresetSection,
    pub private_model: Option<String>,
    /// `Some` changes the selection, `Some(None)` clears it.
    pub select: Option<Option<String>>,
}

/// What the dialog preselects once the daemon has said which utility model the chat uses.
/// A model picked by hand is never replaced, and a Private chat is never left on a model
/// remembered from another chat.
pub fn handoff_preset(
    answer: Result<&HandoffPreference, ()>,
    usable: impl Fn(&str) -> bool,
    picked: bool,
    remembered: bool,
) -> Preset {
    let Ok(answer) = answer else {
        return Preset {
            section: PresetSection::Unknown,
            private_model: None,
            select: (!picked).then_some(None),
        };
    };
    let model = answer.model.clone().filter(|m| usable(m));
    if answer.section.as_deref() == Some("private") {
        return Preset {
            section: PresetSection::Private,
            private_model: model.clone(),
            select: (!picked).then_some(model),
        };
    }
    Preset {
        section: PresetSection::General,
        private_model: None,
        select: (!picked && !remembered && model.is_some()).then_some(model),
    }
}

/// A hand off the daemon is running (`ActiveHandoff`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ActiveHandoff {
    pub model: String,
    pub override_current: bool,
}

/// What `GET /api/sessions/{id}` says about a running hand off.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HandoffRecord {
    pub handoff: Option<ActiveHandoff>,
    pub summary_progress: Option<SummaryProgressSnapshot>,
}

/// One line of `POST /api/sessions/{id}/handoff/stream`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    Status {
        stage: String,
        #[serde(default)]
        model: Option<String>,
    },
    Thinking {
        delta: String,
    },
    Delta {
        delta: String,
    },
    Retry {
        attempt: u32,
        max_retries: u32,
        #[serde(default)]
        retry_in_seconds: u64,
        #[serde(default)]
        error: String,
        #[serde(default)]
        discard: bool,
    },
    Queued {
        waiting: bool,
    },
    Done {
        session: Box<Session>,
    },
    Error {
        message: String,
    },
}

/// Reads the stream to its end. Every way it can end without `done` ends with `Error`.
pub fn read_stream(source: impl BufRead, mut emit: impl FnMut(StreamEvent)) {
    for line in source.lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                emit(StreamEvent::Error {
                    message: error.to_string(),
                });
                return;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let event: StreamEvent = match serde_json::from_str(line.trim()) {
            Ok(event) => event,
            Err(error) => {
                emit(StreamEvent::Error {
                    message: format!("unexpected handoff response: {error}"),
                });
                return;
            }
        };
        let last = matches!(event, StreamEvent::Done { .. } | StreamEvent::Error { .. });
        emit(event);
        if last {
            return;
        }
    }
    emit(StreamEvent::Error {
        message: "Handoff stream ended before completing".to_owned(),
    });
}

impl Client {
    pub fn handoff_preference(&self, session_id: &str) -> Result<HandoffPreference, String> {
        let path = format!("/api/handoff/model?session={}", query(session_id));
        serde_json::from_str(&self.get(&path)?.0)
            .map_err(|e| format!("unexpected handoff model response: {e}"))
    }

    pub fn handoff_record(&self, session_id: &str) -> Result<HandoffRecord, String> {
        let path = format!("/api/sessions/{}", query(session_id));
        serde_json::from_str(&self.get(&path)?.0).map_err(|e| format!("bad session JSON: {e}"))
    }

    /// Runs a hand off and reports each event. The daemon goes on if this connection drops.
    pub fn handoff_stream(
        &self,
        session_id: &str,
        model: &str,
        override_current: bool,
        mut emit: impl FnMut(StreamEvent),
    ) {
        let url = format!(
            "{}/api/sessions/{}/handoff/stream",
            self.base(),
            query(session_id)
        );
        let mut body = serde_json::json!({ "model": model });
        if override_current {
            body["override_current"] = true.into();
        }
        let response = self
            .agent
            .post(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(STREAM_TIMEOUT))
            .build()
            .header("content-type", "application/json")
            .send(body.to_string());
        let mut response = match response {
            Ok(response) => response,
            Err(error) => {
                emit(StreamEvent::Error {
                    message: super::api::format_ureq_error(error),
                });
                return;
            }
        };
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let text = response.body_mut().read_to_string().unwrap_or_default();
            emit(StreamEvent::Error {
                message: error_message(status, &text),
            });
            return;
        }
        read_stream(BufReader::new(response.body_mut().as_reader()), emit);
    }
}
