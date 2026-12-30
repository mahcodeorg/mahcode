//! Devices & relay settings model and HTTP routes (`/api/v1/relay/devices*`).

use serde::Deserialize;
use serde_json::Value;

use super::api::{call_json, daemon, encode, fixture_read, parse_refusal, request_json};
use super::types::{Refusal, nullable};
use crate::model::source::Source;

const TIMEOUT_SECS: u64 = 15;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct RelayDevice {
    #[serde(deserialize_with = "nullable")]
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub platform: String,
    #[serde(deserialize_with = "nullable")]
    pub fingerprint: String,
    pub last_seen_at: Option<Value>,
    #[serde(deserialize_with = "nullable")]
    pub current: bool,
}

impl RelayDevice {
    pub fn last_seen_rfc3339(&self) -> Option<String> {
        let val = self.last_seen_at.as_ref()?;
        match val {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => n
                .as_i64()
                .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0))
                .map(|dt| dt.to_rfc3339()),
            _ => None,
        }
    }
}

pub fn list_devices(source: &Source) -> Result<Vec<RelayDevice>, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "relay_devices", "[]"),
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/v1/relay/devices",
            None,
            TIMEOUT_SECS,
            "relay devices",
        ),
    }
}

pub fn revoke_device(source: &Source, id: &str) -> Result<(), Refusal> {
    let client = daemon(source)?;
    let path = format!("/api/v1/relay/devices/{}", encode(id));
    let (status, text) = request_json(client, "DELETE", &path, None, TIMEOUT_SECS)?;
    if !(200..300).contains(&status) {
        return Err(parse_refusal(status, &text));
    }
    Ok(())
}
