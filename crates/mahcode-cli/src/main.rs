//! # `mahcode` binary entry point.
//!
//! Initializes tracing, parses [`Cli`] arguments, discovers the layered
//! configuration, and dispatches the resolved subcommand to its handler.

use std::process;

use clap::Parser;
use mahcode_cli::{Cli, dispatch, load_config};
use tracing_subscriber::{EnvFilter, fmt};

/// `#[tokio::main]` binary entry point.
///
/// Failures are reported on stderr with a non-zero exit code; there is no
/// panic path here — every subsystem funnels through [`CliError`].
#[tokio::main]
async fn main() {
    fmt().with_env_filter(EnvFilter::from_default_env()).init();

    let cli = Cli::parse();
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

    let command = cli.resolved_command();
    if let Err(e) = dispatch(command, &config).await {
        eprintln!("mahcode: {e}");
        process::exit(1);
    }
}
