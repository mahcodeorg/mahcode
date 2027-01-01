//! The `/api/push` routes of a daemon. The full device token is sent on
//! registration only; no answer carries it back. Errors never quote a request.

use serde::{Deserialize, Serialize};

use super::PushKind;
use crate::model::api::{Client, error_message, format_ureq_error, query};
use crate::model::overview::types::Session;

/// A refusal carries its HTTP status; 0 means no answer at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushError {
    pub status: u16,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub platform: Option<String>,
    pub token_suffix: Option<String>,
    pub app_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Status {
    pub available: bool,
    pub reason: Option<String>,
    /// Absent on an older daemon.
    pub machine_id: Option<String>,
    pub devices: Option<Vec<Device>>,
}

#[derive(Serialize)]
pub struct Registration<'a> {
    pub platform: &'static str,
    pub token: &'a str,
    pub app_id: &'a str,
    pub environment: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub device_name: &'a str,
    pub include_title: bool,
    pub kinds: &'a [PushKind],
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TestResult {
    pub status: String,
    pub reason: Option<String>,
}

fn answer(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<String, PushError> {
    let mut response = result.map_err(|e| PushError {
        status: 0,
        message: format_ureq_error(e),
    })?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(body)
    } else {
        Err(PushError {
            status,
            message: error_message(status, &body),
        })
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, PushError> {
    serde_json::from_str(body).map_err(|e| PushError {
        status: 0,
        message: format!("unexpected push response: {e}"),
    })
}

fn url(client: &Client, path: &str) -> String {
    format!("{}{path}", client.base())
}

pub fn status(client: &Client) -> Result<Status, PushError> {
    parse(&answer(client.agent.get(&url(client, "/api/push")).call())?)
}

pub fn register(client: &Client, body: &Registration<'_>) -> Result<Device, PushError> {
    let payload = serde_json::to_string(body).map_err(|e| PushError {
        status: 0,
        message: e.to_string(),
    })?;
    parse(&answer(
        client
            .agent
            .post(&url(client, "/api/push/devices"))
            .header("content-type", "application/json")
            .send(payload),
    )?)
}

pub fn remove(client: &Client, device_id: &str) -> Result<(), PushError> {
    let path = format!("/api/push/devices/{}", query(device_id));
    answer(client.agent.delete(&url(client, &path)).call()).map(drop)
}

/// The daemon waits for the relay and the store before it answers.
pub fn test(client: &Client, device_id: &str) -> Result<TestResult, PushError> {
    let path = format!("/api/push/devices/{}/test", query(device_id));
    parse(&answer(
        client.agent.post(&url(client, &path)).send_empty(),
    )?)
}

pub fn session(client: &Client, session_id: &str) -> Result<Session, PushError> {
    let path = format!("/api/sessions/{}", query(session_id));
    parse(&answer(client.agent.get(&url(client, &path)).call())?)
}
