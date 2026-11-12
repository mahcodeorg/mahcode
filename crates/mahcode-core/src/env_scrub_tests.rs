use super::*;

#[test]
fn exact_names_are_sensitive() {
    for name in ["MAHCODE_API_TOKEN", "WIRELLM_API_KEY", "MAHCODE_ORACLE"] {
        assert!(is_sensitive_env_name(name), "{name}");
    }
}

#[test]
fn pattern_names_are_sensitive() {
    for name in [
        "FOO_API_KEY",
        "deepseek_api_key",
        "SOME_API_TOKEN",
        "AWS_SECRET_ACCESS_KEY",
        "CLIENT_SECRET",
        "DB_PASSWORD",
        "DB_PASSWORD_FILE",
        "GITHUB_ACCESS_TOKEN",
        "OPENAI_KEY",
        "OPENAI_ORG_KEY",
        "ANTHROPIC_AUTH_KEY",
        "GEMINI_KEY",
        "OPENROUTER_KEY",
    ] {
        assert!(is_sensitive_env_name(name), "{name}");
    }
}

#[test]
fn ordinary_names_are_kept() {
    for name in [
        "HOME",
        "PATH",
        "USER",
        "SHELL",
        "TERM",
        "LANG",
        "SSH_AUTH_SOCK",
        "GIT_AUTHOR_NAME",
        "GIT_SSH_COMMAND",
        "OPENAI_BASE_URL",
        "ANTHROPIC_MODEL",
        "MAHCODE_BIND",
        "MAHCODE_ALLOWED_ORIGINS",
        "MAHCODE_TOOL_ENV_PASSTHROUGH",
        "KEYCHAIN_PATH",
    ] {
        assert!(!is_sensitive_env_name(name), "{name}");
    }
}

#[test]
fn passthrough_parsing_trims_and_uppercases() {
    assert_eq!(
        parse_passthrough(" foo_api_key, ,BAR_SECRET "),
        vec!["FOO_API_KEY".to_string(), "BAR_SECRET".to_string()]
    );
    assert!(parse_passthrough("").is_empty());
}

#[test]
fn sensitive_names_in_honours_passthrough() {
    let vars = ["HOME", "MAHCODE_API_TOKEN", "FOO_API_KEY", "BAR_SECRET"];
    let passthrough = parse_passthrough("foo_api_key");
    let removed = sensitive_names_in(vars, &passthrough);
    assert_eq!(
        removed,
        vec![
            OsString::from("MAHCODE_API_TOKEN"),
            OsString::from("BAR_SECRET")
        ]
    );
}

#[test]
fn explicit_env_after_scrub_survives() {
    // Mirrors the MCP stdio contract: scrub first, then apply configured env.
    let names = sensitive_names_in(["MY_API_KEY"], &[]);
    let mut command = std::process::Command::new("true");
    for name in &names {
        command.env_remove(name);
    }
    command.env("MY_API_KEY", "configured");
    let value = command
        .get_envs()
        .find(|(key, _)| *key == "MY_API_KEY")
        .and_then(|(_, value)| value);
    assert_eq!(value, Some(OsStr::new("configured")));
}
