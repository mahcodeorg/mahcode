//! Command-line argument definitions for `mahcode-cli`.
//!
//! Uses [`clap`] derive with subcommands `run`, `serve`, `web`, `tui`,
//! `config` and global options `--model`, `--agent`, `--project`,
//! `--config`. When no subcommand is given, [`Cli::resolved_command`]
//! defaults to [`Commands::Run`].

use clap::Parser;
use std::path::PathBuf;

/// mahcode — the terminal-native coding agent harness.
#[derive(Debug, Parser)]
#[command(name = "mahcode", version = crate::VERSION)]
pub struct Cli {
    /// Path to a TOML configuration file (overrides discovered configs).
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,

    /// Default LLM model to use for this invocation.
    #[arg(long, global = true)]
    pub model: Option<String>,

    /// Agent profile/name to use for this invocation.
    #[arg(long, global = true)]
    pub agent: Option<String>,

    /// Project root directory for config discovery and session scoping.
    #[arg(long, global = true)]
    pub project: Option<PathBuf>,

    /// Subcommand to execute (defaults to `run` when omitted).
    #[command(subcommand)]
    pub command: Option<Commands>,
}

/// Available mahcode subcommands.
#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum Commands {
    /// Run an agent turn with an optional prompt.
    Run {
        /// Prompt to send to the agent (positional).
        prompt: Option<String>,
        /// Continue an existing session instead of starting a new one.
        #[arg(long)]
        continue_session: Option<String>,
    },
    /// Start the Axum daemon server.
    Serve {
        /// TCP port to bind (overrides config).
        #[arg(long)]
        port: Option<u16>,
        /// Host to bind (overrides config).
        #[arg(long)]
        host: Option<String>,
        /// Linux only: when started as root, drop to `<uid>:<gid>` after
        /// reading secret files (overrides `MAHCODE_RUN_AS`).
        #[arg(long, value_name = "UID:GID")]
        run_as: Option<String>,
    },
    /// Launch the embedded Web UI.
    Web {
        /// TCP port to bind (overrides config).
        #[arg(long)]
        port: Option<u16>,
        /// Do not automatically open a browser.
        #[arg(long)]
        no_open: bool,
    },
    /// Launch the terminal TUI client.
    Tui {
        /// Session to attach to on startup.
        #[arg(long)]
        session: Option<String>,
        /// Remote daemon address (e.g. 127.0.0.1:14040, or http://127.0.0.1:14040).
        #[arg(long)]
        address: Option<String>,
        /// Authentication bearer token for remote daemon.
        #[arg(long)]
        token: Option<String>,
        /// Target project directory on daemon (defaults to current dir locally or /workspace when remote).
        #[arg(long)]
        project_dir: Option<PathBuf>,
    },
    /// Inspect or set configuration keys.
    Config {
        /// Configuration key to inspect (optional).
        key: Option<String>,
    },
    /// Manage Sign in with ChatGPT credentials for subscription inference.
    Auth {
        #[command(subcommand)]
        action: AuthAction,
    },
    /// Trust or untrust the current project's MCP configuration.
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
}

#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum AuthAction {
    /// Sign in with ChatGPT in your browser.
    Login,
    /// Show whether a ChatGPT account is connected.
    Status,
    /// Remove mahcode's saved ChatGPT credentials.
    Logout,
    /// Show account-specific model slugs without adding them to config.
    Models,
}

/// MCP server operations and per-project trust management.
#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum McpAction {
    /// Allow project-local MCP servers to launch or connect for this project.
    Trust,
    /// Block project-local MCP servers for this project.
    Untrust,
    /// Run the MCP server over standard input/output (stdio JSON-RPC 2.0).
    Serve,
}

impl Cli {
    /// Resolve the effective subcommand, defaulting to [`Commands::Run`]
    /// when no subcommand was supplied on the command line.
    pub fn resolved_command(&self) -> Commands {
        self.command.clone().unwrap_or(Commands::Run {
            prompt: None,
            continue_session: None,
        })
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
