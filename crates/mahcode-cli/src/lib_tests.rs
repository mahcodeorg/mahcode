//! Unit tests for crate-level `mahcode-cli` exports.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `lib.rs`.

use clap::Parser;

use super::*;

#[test]
fn version_matches_cargo_pkg_version() {
    assert!(!VERSION.is_empty());
    assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
}

#[test]
fn cli_error_display_strings() {
    assert_eq!(
        CliError::Config("missing required key".to_string()).to_string(),
        "configuration error: missing required key"
    );
    assert_eq!(
        CliError::Daemon("spawn failed".to_string()).to_string(),
        "daemon error: spawn failed"
    );
    assert_eq!(
        CliError::Server("port already in use".to_string()).to_string(),
        "server error: port already in use"
    );
    assert_eq!(
        CliError::Tui("terminal init failed".to_string()).to_string(),
        "TUI error: terminal init failed"
    );
    assert_eq!(
        CliError::Toml(
            toml::from_str::<serde_json::Value>("[unterminated").unwrap_err()
        )
        .to_string(),
        format!(
            "TOML error: {}",
            toml::from_str::<serde_json::Value>("[unterminated").unwrap_err()
        )
    );
}

#[test]
fn io_error_converts_into_cli_error() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file missing");
    let cli_err: CliError = io_err.into();
    assert!(matches!(cli_err, CliError::Io(_)));
    assert!(cli_err
        .to_string()
        .starts_with("I/O error: file missing"));
}

#[test]
fn toml_error_converts_into_cli_error() {
    let toml_err = toml::from_str::<serde_json::Value>("[unterminated").unwrap_err();
    let cli_err: CliError = toml_err.into();
    assert!(matches!(cli_err, CliError::Toml(_)));
}

#[test]
fn mahcode_config_defaults() {
    let config = MahcodeConfig::default();
    assert_eq!(config.server_port(), 4040);
    assert_eq!(config.server_host(), "127.0.0.1");
    assert_eq!(config.default_model.as_deref(), Some("wirellm/main"));
    assert!(config.default_agent.is_none());
    assert_eq!(
        config.wirellm_url.as_deref(),
        Some("http://127.0.0.1:8765/v1")
    );
    assert!(config.wirellm_key.is_none());
    assert!(config.provider.is_none());
}

#[test]
fn cli_re_exports_are_public() {
    // All of these must be reachable from `mahcode_cli` directly.
    let _cli = Cli::try_parse_from(["mahcode", "run", "hello"]).expect("parses");
    let _cmd: Commands = Commands::Config { key: None };
    let _config = MahcodeConfig::default();
    let _err = CliError::Daemon("test".to_string());
    drop((_cli, _cmd, _config, _err));
}

#[tokio::test]
async fn daemon_mgr_health_check_is_re_exported() {
    // `check_daemon_health` must be reachable from the crate root, and a
    // connection failure must surface as `Ok(false)`, never as an `Err`.
    let healthy = check_daemon_health("127.0.0.1", 1)
        .await
        .expect("connection failure returns Ok(false), not an error");
    assert!(!healthy, "nothing should be listening on port 1");
}

#[test]
fn daemon_mgr_open_browser_is_re_exported() {
    // Signature check: `open_browser` is part of the public crate API.
    let _opener: fn(&str) -> Result<(), CliError> = open_browser;
    let _ = _opener;
}
