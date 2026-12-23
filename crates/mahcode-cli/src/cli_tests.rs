//! Unit tests for `cli` — `clap` derive argument parsing.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `cli.rs`.

use std::path::Path;

use clap::Parser;

use super::*;

#[test]
fn run_command_with_positional_prompt() {
    let cli = Cli::try_parse_from(["mahcode", "run", "fix the bug"]).expect("parses");
    assert_eq!(cli.model, None);
    assert_eq!(cli.agent, None);
    assert_eq!(cli.project, None);
    assert_eq!(cli.config, None);
    match cli.resolved_command() {
        Commands::Run {
            prompt,
            continue_session,
        } => {
            assert_eq!(prompt.as_deref(), Some("fix the bug"));
            assert_eq!(continue_session, None);
        }
        other => panic!("expected Run, got {other:?}"),
    }
}

#[test]
fn run_command_with_continue_session_flag() {
    let cli = Cli::try_parse_from([
        "mahcode",
        "run",
        "--continue-session",
        "sess-abc",
        "please continue",
    ])
    .expect("parses");
    match cli.resolved_command() {
        Commands::Run {
            prompt,
            continue_session,
        } => {
            assert_eq!(prompt.as_deref(), Some("please continue"));
            assert_eq!(continue_session.as_deref(), Some("sess-abc"));
        }
        other => panic!("expected Run, got {other:?}"),
    }
}

#[test]
fn serve_command_with_port_and_host() {
    let cli = Cli::try_parse_from(["mahcode", "serve", "--port", "8080", "--host", "0.0.0.0"])
        .expect("parses");
    match cli.resolved_command() {
        Commands::Serve { port, host, .. } => {
            assert_eq!(port, Some(8080));
            assert_eq!(host.as_deref(), Some("0.0.0.0"));
        }
        other => panic!("expected Serve, got {other:?}"),
    }
}

#[test]
fn serve_command_defaults() {
    let cli = Cli::try_parse_from(["mahcode", "serve"]).expect("parses");
    match cli.resolved_command() {
        Commands::Serve { port, host, .. } => {
            assert_eq!(port, None);
            assert_eq!(host, None);
        }
        other => panic!("expected Serve, got {other:?}"),
    }
}

#[test]
fn web_command_with_no_open() {
    let cli =
        Cli::try_parse_from(["mahcode", "web", "--port", "3000", "--no-open"]).expect("parses");
    match cli.resolved_command() {
        Commands::Web { port, no_open } => {
            assert_eq!(port, Some(3000));
            assert!(no_open);
        }
        other => panic!("expected Web, got {other:?}"),
    }
}

#[test]
fn web_command_defaults() {
    let cli = Cli::try_parse_from(["mahcode", "web"]).expect("parses");
    match cli.resolved_command() {
        Commands::Web { port, no_open } => {
            assert_eq!(port, None);
            assert!(!no_open);
        }
        other => panic!("expected Web, got {other:?}"),
    }
}

#[test]
fn tui_command_with_session() {
    let cli = Cli::try_parse_from([
        "mahcode",
        "tui",
        "--session",
        "sess-1",
        "--project-dir",
        "/workspace",
    ])
    .expect("parses");
    match cli.resolved_command() {
        Commands::Tui {
            session,
            project_dir,
            ..
        } => {
            assert_eq!(session.as_deref(), Some("sess-1"));
            assert_eq!(
                project_dir.as_deref(),
                Some(std::path::Path::new("/workspace"))
            );
        }
        other => panic!("expected Tui, got {other:?}"),
    }
}

#[test]
fn tui_command_defaults() {
    let cli = Cli::try_parse_from(["mahcode", "tui"]).expect("parses");
    assert!(!cli.no_navigation);
    match cli.resolved_command() {
        Commands::Tui { session, .. } => assert_eq!(session, None),
        other => panic!("expected Tui, got {other:?}"),
    }
}

#[test]
fn no_navigation_flag_parses_for_root_and_tui_subcommand() {
    let root = Cli::try_parse_from(["mahcode", "--no-navigation"]).expect("parses");
    assert!(root.no_navigation);

    let sub = Cli::try_parse_from(["mahcode", "tui", "--no-navigation"]).expect("parses");
    assert!(sub.no_navigation);
}

#[test]
fn config_command_with_and_without_key() {
    let with_key = Cli::try_parse_from(["mahcode", "config", "server.port"]).expect("parses");
    match with_key.resolved_command() {
        Commands::Config { key } => assert_eq!(key.as_deref(), Some("server.port")),
        other => panic!("expected Config, got {other:?}"),
    }

    let without_key = Cli::try_parse_from(["mahcode", "config"]).expect("parses");
    match without_key.resolved_command() {
        Commands::Config { key } => assert_eq!(key, None),
        other => panic!("expected Config, got {other:?}"),
    }
}

#[test]
fn auth_commands_parse_login_status_and_logout() {
    assert!(matches!(
        Cli::try_parse_from(["mahcode", "auth", "login"])
            .unwrap()
            .resolved_command(),
        Commands::Auth {
            action: AuthAction::Login
        }
    ));
    assert!(matches!(
        Cli::try_parse_from(["mahcode", "auth", "status"])
            .unwrap()
            .resolved_command(),
        Commands::Auth {
            action: AuthAction::Status
        }
    ));
    assert!(matches!(
        Cli::try_parse_from(["mahcode", "auth", "logout"])
            .unwrap()
            .resolved_command(),
        Commands::Auth {
            action: AuthAction::Logout
        }
    ));
    assert!(matches!(
        Cli::try_parse_from(["mahcode", "auth", "models"])
            .unwrap()
            .resolved_command(),
        Commands::Auth {
            action: AuthAction::Models
        }
    ));
}

#[test]
fn global_options_bind_before_subcommand() {
    let cli = Cli::try_parse_from([
        "mahcode",
        "--model",
        "claude-3-sonnet",
        "--agent",
        "reviewer",
        "--project",
        "/tmp/myproj",
        "--config",
        "/tmp/myproj/.mahcode/config.toml",
        "run",
        "review this",
    ])
    .expect("parses");
    assert_eq!(cli.model.as_deref(), Some("claude-3-sonnet"));
    assert_eq!(cli.agent.as_deref(), Some("reviewer"));
    assert_eq!(cli.project.as_deref(), Some(Path::new("/tmp/myproj")));
    assert_eq!(
        cli.config.as_deref(),
        Some(Path::new("/tmp/myproj/.mahcode/config.toml"))
    );
    match cli.resolved_command() {
        Commands::Run { prompt, .. } => assert_eq!(prompt.as_deref(), Some("review this")),
        other => panic!("expected Run, got {other:?}"),
    }
}

#[test]
fn no_subcommand_defaults_to_run() {
    let cli = Cli::try_parse_from(["mahcode"]).expect("parses");
    assert!(matches!(cli.resolved_command(), Commands::Run { .. }));
    assert_eq!(cli.command, None);
}

#[test]
fn resolved_command_returns_stored_subcommand() {
    let cli = Cli {
        command: Some(Commands::Serve {
            port: Some(9000),
            host: Some("localhost".to_string()),
            run_as: None,
        }),
        ..Cli::try_parse_from(["mahcode"]).expect("parses")
    };
    match cli.resolved_command() {
        Commands::Serve { port, host, .. } => {
            assert_eq!(port, Some(9000));
            assert_eq!(host.as_deref(), Some("localhost"));
        }
        other => panic!("expected Serve, got {other:?}"),
    }
}

#[test]
fn unknown_subcommand_is_rejected() {
    let err = Cli::try_parse_from(["mahcode", "frobnicate"]).unwrap_err();
    assert!(err.to_string().contains("frobnicate"));
    assert!(err.to_string().contains("run") || err.to_string().contains("subcommand"));
}

#[test]
fn mcp_project_trust_actions_parse() {
    let trust = Cli::try_parse_from(["mahcode", "mcp", "trust"]).expect("trust parses");
    assert!(matches!(
        trust.resolved_command(),
        Commands::Mcp {
            action: crate::cli::McpAction::Trust
        }
    ));

    let untrust = Cli::try_parse_from(["mahcode", "mcp", "untrust"]).expect("untrust parses");
    assert!(matches!(
        untrust.resolved_command(),
        Commands::Mcp {
            action: crate::cli::McpAction::Untrust
        }
    ));

    let serve_local = Cli::try_parse_from(["mahcode", "mcp", "serve"]).expect("serve parses");
    assert_eq!(
        serve_local.resolved_command(),
        Commands::Mcp {
            action: McpAction::Serve { relay: None, port: None }
        }
    );

    let serve_relay = Cli::try_parse_from(["mahcode", "mcp", "serve", "--relay", "work-mac"])
        .expect("serve --relay parses");
    assert_eq!(
        serve_relay.resolved_command(),
        Commands::Mcp {
            action: McpAction::Serve {
                relay: Some("work-mac".to_string()),
                port: None,
            }
        }
    );

    let pair_defaults =
        Cli::try_parse_from(["mahcode", "mcp", "pair", "mahcode://pair?v=1&relay=https://r.example&machine=m1"])
            .expect("pair parses");
    assert_eq!(
        pair_defaults.resolved_command(),
        Commands::Mcp {
            action: McpAction::Pair {
                link: "mahcode://pair?v=1&relay=https://r.example&machine=m1".to_string(),
                name: None,
                device_name: "mahcode-cli".to_string(),
            }
        }
    );

    let pair_custom = Cli::try_parse_from([
        "mahcode",
        "mcp",
        "pair",
        "mahcode://pair?v=1&relay=https://r.example&machine=m1",
        "--name",
        "home",
        "--device-name",
        "laptop",
    ])
    .expect("pair custom parses");
    assert_eq!(
        pair_custom.resolved_command(),
        Commands::Mcp {
            action: McpAction::Pair {
                link: "mahcode://pair?v=1&relay=https://r.example&machine=m1".to_string(),
                name: Some("home".to_string()),
                device_name: "laptop".to_string(),
            }
        }
    );
}

#[test]
fn server_actions_parse() {
    let parse = |args: &[&str]| {
        let mut full = vec!["mahcode", "server"];
        full.extend_from_slice(args);
        match Cli::try_parse_from(full).expect("parses").resolved_command() {
            Commands::Server { action } => action,
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(parse(&["start"]), ServerAction::Start);
    assert_eq!(parse(&["stop"]), ServerAction::Stop);
    assert_eq!(parse(&["restart"]), ServerAction::Restart);
    assert_eq!(parse(&["status"]), ServerAction::Status);
    assert_eq!(parse(&["uninstall"]), ServerAction::Uninstall);
    assert_eq!(parse(&["install"]), ServerAction::Install { binary: None });
    assert_eq!(
        parse(&["install", "--binary", "/x/mahcode"]),
        ServerAction::Install { binary: Some("/x/mahcode".into()) }
    );
    assert_eq!(parse(&["logs"]), ServerAction::Logs { follow: false, lines: 100 });
    assert_eq!(parse(&["logs", "-f", "-n", "5"]), ServerAction::Logs { follow: true, lines: 5 });
}
