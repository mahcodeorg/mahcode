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
    assert_eq!(
        mahcode_core::platform::find_executable_in_dirs("agy", [dir.path().to_path_buf()]),
        None
    );

    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    assert_eq!(
        mahcode_core::platform::find_executable_in_dirs("agy", [dir.path().to_path_buf()]),
        Some(agy)
    );

    assert_eq!(
        mahcode_core::platform::find_executable_in_dirs("missing", [dir.path().to_path_buf()]),
        None
    );
}

#[test]
fn parse_agy_models_handles_carriage_return_spinner_prefix() {
    let raw = "\r⠋ Fetching available models...\r⠦ Fetching available models...\rgemini-4-neon-high\tGemini 4 Neon (High)\n";
    let models = parse_agy_models_output(raw);
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "antigravity/default");
    assert_eq!(models[1].id, "antigravity/gemini-4-neon-high");
    assert_eq!(models[1].name, "Gemini 4 Neon (High)");
}

#[test]
fn agy_models_timeout_allows_cold_starts() {
    assert!(AGY_MODELS_TIMEOUT >= Duration::from_secs(15));
}

#[cfg(unix)]
#[tokio::test]
async fn discover_antigravity_models_falls_back_on_timeout_and_parses_when_fast() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");

    let slow_agy = dir.path().join("agy-slow");
    std::fs::write(&slow_agy, "#!/bin/sh\nsleep 2\n").expect("write slow script");
    std::fs::set_permissions(&slow_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let timed_out =
        discover_antigravity_models_with_timeout(&slow_agy, Duration::from_millis(80)).await;
    assert_eq!(timed_out.len(), 1);
    assert_eq!(timed_out[0].id, "antigravity/default");

    let fast_agy = dir.path().join("agy-fast");
    std::fs::write(
        &fast_agy,
        "#!/bin/sh\nprintf 'gemini-4-neon-high\\tGemini 4 Neon (High)\\n'\n",
    )
    .expect("write fast script");
    std::fs::set_permissions(&fast_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let discovered =
        discover_antigravity_models_with_timeout(&fast_agy, Duration::from_secs(5)).await;
    assert_eq!(discovered.len(), 2);
    assert_eq!(discovered[0].id, "antigravity/default");
    assert_eq!(discovered[1].id, "antigravity/gemini-4-neon-high");
}

#[test]
fn parse_agy_login_status_handles_signed_in_signed_out_and_unknown_flag() {
    assert_eq!(
        parse_agy_login_status(true, Some(0), "Signed in as user@example.com"),
        AntigravityAuthStatus::SignedIn
    );
    assert_eq!(
        parse_agy_login_status(false, Some(1), "Not signed in."),
        AntigravityAuthStatus::SignedOut
    );
    assert_eq!(
        parse_agy_login_status(
            false,
            Some(1),
            "not signed in (no saved credentials); run 'agy login' to sign in with a personal Google account"
        ),
        AntigravityAuthStatus::SignedOut
    );
    // Offline / network errors must NOT be treated as signed out!
    assert_eq!(
        parse_agy_login_status(
            false,
            Some(1),
            r#"could not verify saved credentials: Post "https://oauth2.googleapis.com/token": dial tcp: lookup oauth2.googleapis.com: no such host"#
        ),
        AntigravityAuthStatus::Unknown
    );
    assert_eq!(
        parse_agy_login_status(false, Some(2), "error: unknown flag --status"),
        AntigravityAuthStatus::Unknown
    );
    assert_eq!(
        parse_agy_login_status(false, Some(1), "unrecognized command 'login'"),
        AntigravityAuthStatus::Unknown
    );
    assert_eq!(
        parse_agy_login_status(false, Some(1), "invalid subcommand 'login'"),
        AntigravityAuthStatus::Unknown
    );
    assert_eq!(
        parse_agy_login_status(false, Some(1), "Usage: agy [OPTIONS]"),
        AntigravityAuthStatus::Unknown
    );
}

#[cfg(unix)]
#[tokio::test]
async fn signed_out_agy_skips_model_discovery_without_running_models_subcommand() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let marker = dir.path().join("models-called");
    let fake_agy = dir.path().join("agy-signed-out");
    std::fs::write(
        &fake_agy,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"login\" ] && [ \"$2\" = \"--status\" ]; then\n  echo 'Not signed in'\n  exit 1\nfi\ntouch \"{}\"\nprintf 'gemini-4-neon-high\\tGemini 4 Neon (High)\\n'\n",
            marker.display()
        ),
    )
    .expect("write fake agy");
    std::fs::set_permissions(&fake_agy, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    clear_antigravity_auth_cache();

    let discovered =
        discover_antigravity_models_with_timeout(&fake_agy, Duration::from_secs(5)).await;
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].id, "antigravity/default");
    assert!(
        !marker.exists(),
        "agy models must not run when agy login --status reports signed out"
    );
}
