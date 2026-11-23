use super::*;

const SAMPLE: &str = r#"{"type":"system","subtype":"init","session_id":"x"}
not json at all
{"type":"control_response","response":{"subtype":"success","request_id":"r1","response":{"commands":[],"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","description":"Opus 5.5 · Best","supportsEffort":true,"supportedEffortLevels":["low","high"],"extra":1},{"value":"claude-haiku-4-5-20251001","resolvedModel":"claude-haiku-4-5-20251001","displayName":"Haiku 4.5","supportsThinkingOff":true}]}}}
{"type":"result"}"#;

#[test]
fn parses_models_from_control_response() {
    let models = parse_initialize_models(SAMPLE).expect("models");
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].value, "default");
    assert_eq!(models[0].resolved_model.as_deref(), Some("claude-opus-5-5"));
    assert!(models[0].supports_effort);
    assert_eq!(models[0].supported_effort_levels, ["low", "high"]);
    assert_eq!(models[1].display_name, "Haiku 4.5");
    assert!(!models[1].supports_effort);
    assert!(models[1].supported_effort_levels.is_empty());
}

#[test]
fn empty_or_missing_models_is_none() {
    assert!(parse_initialize_models("").is_none());
    assert!(parse_initialize_models(r#"{"type":"system"}"#).is_none());
    assert!(parse_initialize_models(r#"{"type":"control_response","response":{"response":{"models":[]}}}"#).is_none());
    assert!(parse_initialize_models(r#"{"type":"control_response","response":{"response":{}}}"#).is_none());
}

/// Manual sanity check against the real CLI (no API call). Run with
/// `cargo test -p mahcode-server probe_real_cli -- --ignored --nocapture`.
#[tokio::test]
#[ignore]
async fn probe_real_cli() {
    let bin = crate::dispatch_external::find_claude_binary().expect("claude installed");
    let models = probe_claude_models(&bin).await.expect("models");
    for m in crate::claude_code_discovery::claude_code_models_from(&models) {
        println!("{} | {}", m.id, m.name);
    }
}
