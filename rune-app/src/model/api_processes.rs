//! HTTP calls for background process logs and termination.

use std::time::Duration;

use serde::Deserialize;

use super::api::{Client, error_message, query};
use super::wire::BackgroundProcessWire;

/// Bytes of log requested per fetch (64 KB).
pub const LOG_TAIL_BYTES: usize = 65_536;

/// Body of `GET /api/processes/{id}/log`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ProcessLogResponse {
    pub text: String,
    pub truncated: bool,
}

pub fn parse_process_log(body: &str) -> Result<ProcessLogResponse, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected process log response: {e}"))
}

pub fn parse_process(body: &str) -> Result<BackgroundProcessWire, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected process response: {e}"))
}

impl Client {
    pub fn process_log(
        &self,
        process_id: &str,
        tail_bytes: usize,
    ) -> Result<ProcessLogResponse, String> {
        let path = format!(
            "/api/processes/{}/log?tail_bytes={tail_bytes}",
            query(process_id)
        );
        parse_process_log(&self.get(&path)?.0)
    }

    pub fn kill_process(&self, process_id: &str) -> Result<BackgroundProcessWire, String> {
        let url = format!("{}/api/processes/{}/kill", self.base, query(process_id));
        let mut response = self
            .agent
            .post(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .send_empty()
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return parse_process(&body);
        }
        Err(error_message(status, &body))
    }
}
