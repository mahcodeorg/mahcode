//! # `mahcode` binary entry point.
//!
//! Initializes tracing, parses [`Cli`] arguments, hardens the process for
//! `serve` (secret resolution, optional privilege drop — see
//! [`mahcode_cli::privilege`]), discovers the layered configuration, and
//! dispatches the resolved subcommand to its handler.

use std::process;

use clap::Parser;
use mahcode_cli::{Cli, Commands, dispatch, load_config, privilege};
use mahcode_tools::document;
use tracing_subscriber::{EnvFilter, fmt};

/// Binary entry point.
///
/// Daemon hardening runs here, before the tokio runtime spawns any worker
/// threads, so the privilege drop applies to a single-threaded process.
/// Failures are reported on stderr with a non-zero exit code.
fn main() {
    // A document is parsed in a copy of ourselves, before anything else starts.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == document::worker::ARG)
        && let Some(path) = args.next()
    {
        process::exit(document::worker::serve(std::path::Path::new(&path)));
    }
    // Linux keeps `/proc/self/exe` working after the binary is replaced.
    if cfg!(target_os = "linux") {
        document::worker::set_program("/proc/self/exe".into());
    } else if let Ok(program) = std::env::current_exe() {
        document::worker::set_program(program);
    }
    // Chrome starts the native host as `<binary> chrome-extension://<id>/`.
    // Route it before clap and tracing: stdout must carry protocol frames only.
    #[cfg(all(unix, feature = "browser"))]
    {
        let args: Vec<String> = std::env::args().collect();
        if mahcode_cli::browser_cmd::is_native_host_launch(&args) {
            if let Err(e) = mahcode_cli::browser_cmd::run_native_host() {
                eprintln!("mahcode browser host: {e}");
                process::exit(1);
            }
            return;
        }
    }
    let cli = Cli::parse();
    let command = cli.resolved_command();
    #[cfg(all(unix, feature = "browser"))]
    if let Commands::Browser { action: mahcode_cli::cli::BrowserAction::Host } = &command {
        // Same as a Chrome launch: no tracing on stdout.
        if let Err(e) = mahcode_cli::browser_cmd::run_native_host() {
            eprintln!("mahcode browser host: {e}");
            process::exit(1);
        }
        return;
    }
    init_tracing(&command);
    if let Commands::Serve { run_as, .. } = &command {
        if let Err(e) = privilege::prepare_daemon(run_as.as_deref()) {
            eprintln!("mahcode: {e}");
            process::exit(1);
        }
    }
    if let Commands::RelayServer { .. } = &command {
        // Read the (root-only) enrollment token and push keys before an optional
        // `MAHCODE_RUN_AS` drop, then harden like `serve`.
        let prepared = mahcode_server::relay::config::preload_enroll_token()
            .and_then(|()| {
                mahcode_server::relay::push::preload_keys();
                privilege::prepare_daemon(None)
            });
        if let Err(e) = prepared {
            eprintln!("mahcode: {e}");
            process::exit(1);
        }
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("mahcode: failed to start async runtime: {e}");
            process::exit(1);
        }
    };
    runtime.block_on(run(cli, command));
}

/// `RUST_LOG` wins when set. Otherwise the daemons log the server's own
/// `info` events (turn lifecycle, engine stdin closes) so a launchd/systemd
/// log file is useful for debugging; interactive commands stay at the
/// library default (errors only) so nothing is drawn over the TUI.
fn init_tracing(command: &Commands) {
    let daemon = matches!(command, Commands::Serve { .. } | Commands::RelayServer { .. });
    let filter = match EnvFilter::try_from_default_env() {
        Ok(filter) => filter,
        Err(_) if daemon => EnvFilter::new("warn,mahcode_server=info,mahcode_agent=info"),
        Err(_) => EnvFilter::from_default_env(),
    };
    fmt().with_env_filter(filter).init();
}

async fn run(cli: Cli, command: Commands) {
    let mut config = match load_config(cli.config.as_deref(), cli.project.as_deref()) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("mahcode: {e}");
            process::exit(1);
        }
    };

    if let Err(e) = config.apply_model_override(cli.model.as_deref()) {
        eprintln!("mahcode: {e}");
        process::exit(1);
    }
    config.no_navigation = cli.no_navigation;

    if let Err(e) = dispatch(command, &config).await {
        eprintln!("mahcode: {e}");
        process::exit(1);
    }
}
