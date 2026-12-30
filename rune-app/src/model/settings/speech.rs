//! Speech recognition settings model and HTTP routes (`/api/v1/speech-recognition*`).

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::api::{call_json, daemon, fixture_read};
use super::types::{Refusal, nullable};
use crate::model::source::Source;

const TIMEOUT_SECS: u64 = 180;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct SpeechSettings {
    #[serde(deserialize_with = "nullable")]
    pub engine: String,
    pub file: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub server_url: String,
    #[serde(deserialize_with = "nullable")]
    pub server_model: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct FoundSpeechFile {
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SpeechStatus {
    #[serde(deserialize_with = "nullable")]
    pub engine: String,
    pub file: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub server_url: String,
    #[serde(deserialize_with = "nullable")]
    pub server_model: String,
    #[serde(deserialize_with = "nullable")]
    pub state: String,
    #[serde(deserialize_with = "nullable")]
    pub can_manage: bool,
    #[serde(deserialize_with = "nullable")]
    pub size_bytes: u64,
    #[serde(deserialize_with = "nullable")]
    pub downloaded_bytes: u64,
    #[serde(deserialize_with = "nullable")]
    pub disk_bytes: u64,
    #[serde(deserialize_with = "nullable")]
    pub can_download: bool,
    pub error: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub found: Vec<FoundSpeechFile>,
}

impl SpeechStatus {
    pub fn settings(&self) -> SpeechSettings {
        SpeechSettings {
            engine: self.engine.clone(),
            file: self.file.clone(),
            server_url: self.server_url.clone(),
            server_model: self.server_model.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SpeechTest {
    #[serde(deserialize_with = "nullable")]
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub millis: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechAction {
    Save(SpeechSettings),
    Download,
    Remove,
}

pub fn load_status(source: &Source) -> Result<SpeechStatus, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "speech", "{}"),
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/v1/speech-recognition",
            None,
            TIMEOUT_SECS,
            "speech recognition",
        ),
    }
}

pub fn run_action(source: &Source, action: SpeechAction) -> Result<SpeechStatus, Refusal> {
    let client = daemon(source)?;
    match action {
        SpeechAction::Save(settings) => {
            let body = json!({
                "engine": settings.engine,
                "file": settings.file,
                "server_url": settings.server_url,
                "server_model": settings.server_model,
            });
            call_json(
                client,
                "PUT",
                "/api/v1/speech-recognition",
                Some(&body),
                TIMEOUT_SECS,
                "speech recognition",
            )
        }
        SpeechAction::Download => call_json(
            client,
            "POST",
            "/api/v1/speech-recognition/model",
            None,
            TIMEOUT_SECS,
            "speech recognition",
        ),
        SpeechAction::Remove => call_json(
            client,
            "DELETE",
            "/api/v1/speech-recognition/model",
            None,
            TIMEOUT_SECS,
            "speech recognition",
        ),
    }
}

pub fn run_test(source: &Source) -> Result<SpeechTest, Refusal> {
    let client = daemon(source)?;
    call_json(
        client,
        "POST",
        "/api/v1/speech-recognition/test",
        None,
        TIMEOUT_SECS,
        "speech recognition test",
    )
}
