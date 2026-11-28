use super::*;

#[test]
fn parse_agy_models_output_parses_models_and_effort() {
    let raw = r#"
⠋ Fetching available models...⠙ Fetching available models...
gemini-4-argon-medium           Gemini 4 Argon (Medium)
gemini-4-argon-high             Gemini 4 Argon (High)
gemini-3.8-flash-high           Gemini 3.8 Flash (High)
gemini-3.8-flash-low            Gemini 3.8 Flash (Low)
claude-sonnet-5-5-high          Claude Sonnet 5.5 (High)
gpt-oss-120b-medium             GPT-OSS 120B (Medium)
"#;

    let models = parse_agy_models_output(raw);

    // default + 6 models = 7
    assert_eq!(models.len(), 7);

    assert_eq!(models[0].id, "antigravity/default");
    assert_eq!(models[0].name, "Antigravity (Default)");
    assert_eq!(models[0].context_window_tokens, Some(1_000_000));

    let flash_high = models
        .iter()
        .find(|m| m.id == "antigravity/gemini-3.8-flash-high")
        .expect("flash-high found");
    assert_eq!(flash_high.name, "Gemini 3.8 Flash (High)");
    assert_eq!(flash_high.context_window_tokens, Some(1_000_000));

    let sonnet = models
        .iter()
        .find(|m| m.id == "antigravity/claude-sonnet-5-5-high")
        .expect("sonnet found");
    assert_eq!(sonnet.name, "Claude Sonnet 5.5 (High)");
    assert_eq!(sonnet.context_window_tokens, Some(200_000));

    let gpt = models
        .iter()
        .find(|m| m.id == "antigravity/gpt-oss-120b-medium")
        .expect("gpt found");
    assert_eq!(gpt.name, "GPT-OSS 120B (Medium)");
    assert_eq!(gpt.context_window_tokens, Some(128_000));
}

#[test]
fn parse_agy_models_handles_empty_or_spinner_only() {
    let raw = "⠋ Fetching available models...\n";
    let models = parse_agy_models_output(raw);
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "antigravity/default");
}

#[test]
fn is_antigravity_installed_matches_binary_lookup() {
    // Machine-independent: installation is exactly "an agy binary was found".
    assert_eq!(is_antigravity_installed(), find_agy_binary().is_some());
}

#[cfg(unix)]
#[test]
fn is_executable_file_requires_an_executable_regular_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let agy = dir.path().join("agy");
    std::fs::write(&agy, "#!/bin/sh\n").expect("write");

    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    assert!(!is_executable_file(&agy));

    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert!(is_executable_file(&agy));

    assert!(!is_executable_file(dir.path()));
    assert!(!is_executable_file(&dir.path().join("missing")));
}
