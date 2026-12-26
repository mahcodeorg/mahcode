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

    /// Launch the TUI with the left navigation sidebar hidden.
    #[arg(long, global = true)]
    pub no_navigation: bool,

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
    /// Run the public relay server (remote access rendezvous, no tools).
    RelayServer {
        /// Address to bind.
        #[arg(long, default_value = "0.0.0.0")]
        host: String,
        /// TCP port to bind.
        #[arg(long, default_value_t = 8080)]
        port: u16,
        /// Directory holding `relay.db`.
        #[arg(long, default_value = "/data")]
        data_dir: PathBuf,
    },
    /// Remote access through a mahcode relay (talks to the local daemon).
    Relay {
        #[command(subcommand)]
        action: RelayAction,
    },
    /// Download the latest release and replace this binary (and the desktop app).
    Update {
        /// Do not ask before restarting the service.
        #[arg(long)]
        yes: bool,
        /// Only report whether a newer release exists.
        #[arg(long)]
        check: bool,
    },
    /// Run the daemon as an OS background service (launchd / systemd --user).
    Server {
        #[command(subcommand)]
        action: ServerAction,
    },
    /// Browser control module: extension + native messaging host.
    #[cfg(all(unix, feature = "browser"))]
    Browser {
        #[command(subcommand)]
        action: BrowserAction,
    },
}

/// `mahcode browser …` operations (optional `browser` feature).
#[cfg(all(unix, feature = "browser"))]
#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum BrowserAction {
    /// Unpack the extension and register the native host with every
    /// installed Chromium-family browser. Enables the browser tools.
    Install {
        /// Binary the browser launches as host (default: this executable).
        #[arg(long, value_name = "PATH")]
        binary: Option<PathBuf>,
    },
    /// Remove the native host registrations, the unpacked extension and the
    /// socket directory (disables the browser tools).
    Uninstall,
    /// Check each link: manifests, extension files, connected browsers.
    Doctor,
    /// Ask every connected browser to reload the unpacked extension from disk.
    Reload,
    /// Run the native messaging host (Chrome starts this itself).
    Host,
}

/// `mahcode server …` operations.
#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum ServerAction {
    /// (Re)write the service definition and ~/.config/mahcode/daemon.env.
    Install {
        /// Binary the service runs (default: ~/.cargo/bin/mahcode).
        #[arg(long, value_name = "PATH")]
        binary: Option<PathBuf>,
    },
    /// Stop the service and remove its definition (keeps daemon.env).
    Uninstall,
    /// Start the service (installs it first when missing) and wait for health.
    Start,
    /// Stop the service; it stays stopped until `start` (or next login).
    Stop,
    /// Restart the service and wait for health.
    Restart,
    /// Show service state, pid, uptime, binary, health and log location.
    Status,
    /// Rebuild the macOS agent bundle from this binary (used by `update`).
    #[command(hide = true)]
    RefreshBundle,
    /// Show daemon logs.
    Logs {
        /// Keep following the log.
        #[arg(short = 'f', long)]
        follow: bool,
        /// Number of trailing lines to show.
        #[arg(short = 'n', long, default_value_t = 100)]
        lines: usize,
    },
}

/// `mahcode relay …` operations.
#[derive(Debug, Clone, PartialEq, clap::Subcommand)]
pub enum RelayAction {
    /// Register this machine with a relay and start the tunnel.
    Connect {
        /// Relay base URL (https://…).
        url: String,
        /// File holding the relay enrollment token (used once, never stored).
        #[arg(long, value_name = "PATH")]
        enroll_token_file: PathBuf,
        /// Machine label shown on paired devices (default: hostname).
        #[arg(long)]
        name: Option<String>,
    },
    /// Show the relay connection state.
    Status,
    /// Stop the tunnel; `--forget` also unregisters and deletes all devices.
    Disconnect {
        /// Unregister from the relay and delete local relay state.
        #[arg(long)]
        forget: bool,
    },
    /// Pair a new device (interactive; shows a QR code).
    Pair,
    /// List paired devices.
    Devices,
    /// Revoke a paired device by id or unique name prefix.
    Revoke {
        /// Device id or unique name prefix.
        device: String,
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
    Serve {
        /// Serve MCP over a paired relay profile instead of the local daemon.
        #[arg(long)]
        relay: Option<String>,
        /// Local daemon port to connect to (overrides config).
        #[arg(long, conflicts_with = "relay")]
        port: Option<u16>,
    },
    /// Pair this CLI with a remote mahcode daemon via a `mahcode://pair` link.
    Pair {
        /// Pairing link (`mahcode://pair?...`).
        link: String,
        /// Local profile name to save (defaults to the remote machine name).
        #[arg(long)]
        name: Option<String>,
        /// Device name reported to the remote daemon during pairing.
        #[arg(long, default_value = "mahcode-cli")]
        device_name: String,
    },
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
