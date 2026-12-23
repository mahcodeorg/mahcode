//! Errors sent inside a successful event stream, in each client's format.

use crate::error::{ProviderError, stream_error};
use serde_json::json;

fn name(error: &ProviderError) -> String {
    match error {
        ProviderError::Authentication(_) => "auth".into(),
        ProviderError::RateLimit(_) => "rate".into(),
        ProviderError::InvalidRequest(_) => "invalid".into(),
        ProviderError::Stream(_) => "stream".into(),
        ProviderError::ApiError { status, .. } => status.to_string(),
        other => format!("{other:?}"),
    }
}

#[test]
fn classifies_by_status_then_standard_types() {
    for (error, expected) in [
        (json!({"code": 401, "message": "no"}), "auth"),
        (json!({"code": 429, "message": "slow"}), "rate"),
        (json!({"code": "504", "message": "idle"}), "504"),
        (json!({"code": 408}), "stream"),
        (json!({"code": 400, "type": "invalid_request_error"}), "400"),
        (json!({"type": "authentication_error"}), "auth"),
        (json!({"code": "invalid_api_key"}), "auth"),
        (json!({"type": "permission_error"}), "403"),
        (json!({"type": "invalid_request_error"}), "invalid"),
        (json!({"code": "context_length_exceeded"}), "invalid"),
        (json!({"status": "INVALID_ARGUMENT"}), "invalid"),
        (json!({"type": "insufficient_quota"}), "402"),
        (json!({"type": "rate_limit_error"}), "rate"),
        (json!({"status": "RESOURCE_EXHAUSTED"}), "rate"),
        (json!({"type": "overloaded_error"}), "stream"),
        (json!({"code": "server_error"}), "stream"),
        (json!({"message": "upstream went away"}), "stream"),
        (json!("upstream went away"), "stream"),
    ] {
        assert_eq!(name(&stream_error(&error)), expected, "{error}");
    }
}

#[test]
fn every_client_reports_an_in_stream_error_as_an_error() {
    let openai = crate::openai::parse_chat_completion_chunk(
        r#"{"error":{"code":502,"message":"upstream failed"}}"#,
    );
    assert!(matches!(
        openai.as_slice(),
        [Err(ProviderError::ApiError { status: 502, .. })]
    ));

    let anthropic = crate::anthropic::parse_anthropic_sse(
        "error",
        r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    );
    assert!(matches!(anthropic, Err(ProviderError::Stream(_))));

    let gemini = crate::gemini::parse_gemini_sse(
        r#"{"error":{"code":503,"status":"UNAVAILABLE","message":"busy"}}"#,
    );
    assert!(matches!(
        gemini,
        Err(ProviderError::ApiError { status: 503, .. })
    ));

    let (responses, _) = crate::chatgpt::parse_response_event(
        r#"{"type":"response.failed","response":{"error":{"code":"rate_limit_exceeded","message":"slow"}}}"#,
    );
    assert!(matches!(
        responses.as_slice(),
        [Err(ProviderError::RateLimit(_))]
    ));
    let (responses, _) = crate::chatgpt::parse_response_event(
        r#"{"type":"error","code":"server_error","message":"try again"}"#,
    );
    assert!(matches!(responses.as_slice(), [Err(ProviderError::Stream(_))]));
}
