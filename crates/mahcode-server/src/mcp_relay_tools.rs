//! Relay MCP tools (Phase 12 relay design §6.5): read-only status and device
//! listing plus revocation. Deliberately no connect, disconnect, pairing or
//! approval tool — granting remote access must stay with the human.

use serde_json::{Map, Value, json};

use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::relay_client::RelayError;
use crate::routes::AppState;

/// Catalog entries of the relay tools.
pub fn tools_catalog() -> Vec<Value> {
    vec![
        json!({
            "name": "relay_status",
            "description": "Show the mahcode relay connection state (remote access) of this daemon.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "relay_list_devices",
            "description": "List devices paired for remote access through the mahcode relay.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] }
        }),
        json!({
            "name": "relay_revoke_device",
            "description": "Revoke a paired relay device so it can no longer reach this daemon.",
            "inputSchema": {
                "type": "object",
                "properties": { "device_id": { "type": "string", "description": "Device id from relay_list_devices." } },
                "required": ["device_id"]
            }
        }),
    ]
}

fn relay_error(error: RelayError) -> MethodError {
    match error {
        RelayError::NotFound => (ERR_INVALID_PARAMS, "unknown device_id".into(), None),
        other => (ERR_INTERNAL_ERROR, other.to_string(), None),
    }
}

/// Dispatch a relay tool; `None` when `name` is not a relay tool.
pub async fn call(
    state: &AppState,
    name: &str,
    arguments: &Map<String, Value>,
) -> Option<Result<Value, MethodError>> {
    let result = match name {
        "relay_status" => Ok(state.relay.status_json()),
        "relay_list_devices" => state
            .relay
            .list_devices(None)
            .map(Value::from)
            .map_err(relay_error),
        "relay_revoke_device" => match require_str(arguments, "device_id") {
            Ok(id) => {
                tracing::info!(device_id = %id, "relay: device revocation requested via MCP");
                state
                    .relay
                    .revoke_device(id)
                    .await
                    .map(|()| json!({ "revoked": id }))
                    .map_err(relay_error)
            }
            Err(error) => Err(error),
        },
        _ => return None,
    };
    Some(result)
}
