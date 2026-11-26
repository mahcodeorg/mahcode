//! Error mapping for the direct (non-LLM) browser API.

#[cfg(all(unix, feature = "browser"))]
use axum::http::StatusCode;
#[cfg(all(unix, feature = "browser"))]
use mahcode_browser::bridge::BridgeError;
#[cfg(all(unix, feature = "browser"))]
use mahcode_browser::guard::GuardError;
#[cfg(all(unix, feature = "browser"))]
use mahcode_browser::protocol::BrowserResult;
#[cfg(all(unix, feature = "browser"))]
use serde_json::Value;

#[cfg(all(unix, feature = "browser"))]
use crate::browser_direct::DirectError;

#[cfg(all(unix, feature = "browser"))]
pub(crate) fn map_guard_error(err: GuardError) -> DirectError {
    match err {
        GuardError::ToolDisabled(msg) => {
            DirectError::new(StatusCode::FORBIDDEN, "tool_not_allowed", msg)
        }
        GuardError::PolicyDenied(msg) => {
            DirectError::new(StatusCode::FORBIDDEN, "policy_denied", msg)
        }
        GuardError::UploadPathDenied(msg) => {
            DirectError::new(StatusCode::FORBIDDEN, "upload_path_denied", msg)
        }
        GuardError::Bridge(bridge_err) => match bridge_err {
            BridgeError::PinnedBrowserDisconnected(pin) => DirectError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "pinned_browser_disconnected",
                format!("pinned browser ({pin}) is not connected"),
            ),
            BridgeError::AmbiguousBrowser(pin) => DirectError::new(
                StatusCode::CONFLICT,
                "ambiguous_browser",
                format!("more than one connected browser matches ({pin}); narrow the selector"),
            ),
            BridgeError::NoBrowser => DirectError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "pinned_browser_disconnected",
                bridge_err.to_string(),
            ),
            BridgeError::Timeout(secs) => DirectError::new(
                StatusCode::GATEWAY_TIMEOUT,
                "timeout",
                format!("browser did not answer within {secs} seconds"),
            ),
            BridgeError::Cancelled => DirectError::new(
                StatusCode::CONFLICT,
                "cancelled",
                "browser call was cancelled",
            ),
            other => DirectError::new(
                StatusCode::BAD_GATEWAY,
                "transport_error",
                other.to_string(),
            ),
        },
    }
}

/// Map structured `{ "code", "message" }` JSON errors returned by `direct_*`
/// extension operations to HTTP status codes and structured error bodies.
#[cfg(all(unix, feature = "browser"))]
pub(crate) fn map_direct_extension_error(
    remote: &str,
    browser_result: &BrowserResult,
) -> Option<DirectError> {
    if !(remote.starts_with("direct_") || remote == "computer") || !browser_result.is_error {
        return None;
    }
    let parsed = browser_result
        .content
        .iter()
        .filter_map(|item| item.get("text")?.as_str())
        .find_map(|text| serde_json::from_str::<Value>(text).ok())?;
    let (status, code) = match parsed.get("code").and_then(Value::as_str)? {
        "frame_not_found" => (StatusCode::NOT_FOUND, "frame_not_found"),
        "frame_detached" => (StatusCode::CONFLICT, "frame_detached"),
        "eval_error" => (StatusCode::BAD_REQUEST, "eval_error"),
        "result_too_large" => (StatusCode::PAYLOAD_TOO_LARGE, "result_too_large"),
        "element_not_found" => (StatusCode::NOT_FOUND, "element_not_found"),
        "element_not_visible" => (StatusCode::CONFLICT, "element_not_visible"),
        "invalid_element" => (StatusCode::BAD_REQUEST, "invalid_element"),
        "upload_path_denied" => (StatusCode::FORBIDDEN, "upload_path_denied"),
        "occluded_by_stop_control" => (StatusCode::CONFLICT, "occluded_by_stop_control"),
        "input_not_delivered" => (StatusCode::CONFLICT, "input_not_delivered"),
        "blank_capture" => (StatusCode::BAD_GATEWAY, "blank_capture"),
        "timeout" => (StatusCode::GATEWAY_TIMEOUT, "timeout"),
        _ => return None,
    };
    let message = parsed["message"]
        .as_str()
        .unwrap_or("Direct browser operation failed");
    Some(DirectError::new(status, code, message))
}
