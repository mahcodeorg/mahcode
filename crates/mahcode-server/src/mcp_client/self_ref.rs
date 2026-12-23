//! Skip imported MCP servers that are this daemon itself (e.g. a Claude Code
//! `local-mahcode` entry, over HTTP or as `mahcode mcp serve`). Its tools are
//! built in ([`crate::native_mcp`]), so connecting would only duplicate them.
//! Relay entries and other mahcode daemons (another port or data directory)
//! are kept.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};

use super::McpServerStatus;
use super::config::{McpServerConfig, ServerTransport};

/// Status shown for a skipped self-reference.
pub const SELF_REFERENCE: &str = "skipped: points at this mahcode daemon";

static LISTEN_PORT: AtomicU16 = AtomicU16::new(0);

/// Record the port this daemon listens on (called once after binding).
pub fn set_listen_port(port: u16) {
    LISTEN_PORT.store(port, Ordering::Relaxed);
}

#[cfg_attr(test, allow(dead_code))]
pub fn listen_port() -> Option<u16> {
    match LISTEN_PORT.load(Ordering::Relaxed) {
        0 => None,
        port => Some(port),
    }
}

/// Whether `url` is this daemon's MCP endpoint on a loopback address.
pub fn is_self_url(url: &str, port: u16) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let loopback = match parsed.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    };
    loopback
        && parsed.port_or_known_default() == Some(port)
        && parsed.path().trim_end_matches('/') == "/api/mcp"
}

/// What makes a stdio `mcp serve` entry reach this daemon.
pub(super) struct Daemon {
    pub port: u16,
    pub data_dir: PathBuf,
    pub home: Option<PathBuf>,
    pub exe: Option<PathBuf>,
}

impl Daemon {
    #[cfg_attr(test, allow(dead_code))]
    fn current(port: u16) -> Self {
        Self {
            port,
            data_dir: crate::daemon::default_data_dir(),
            home: std::env::var_os("HOME").map(PathBuf::from),
            exe: std::env::current_exe().ok(),
        }
    }

    fn is_mahcode(&self, command: &str) -> bool {
        let command = Path::new(command);
        let Some(name) = command.file_name() else {
            return false;
        };
        let exe = self.exe.as_deref();
        name == "mahcode"
            || name == "mc"
            || exe.and_then(Path::file_name) == Some(name)
            || exe.is_some_and(|exe| std::fs::canonicalize(command).is_ok_and(|c| c == exe))
    }

    /// The daemon's default data directory for a given `HOME`.
    fn data_dir_for(&self, env: &BTreeMap<String, String>) -> PathBuf {
        if let Some(dir) = env.get("MAHCODE_DATA_DIR") {
            return PathBuf::from(dir);
        }
        match env.get("HOME") {
            Some(home) if Some(Path::new(home)) != self.home.as_deref() => {
                Path::new(home).join(".local/share/mahcode")
            }
            _ => self.data_dir.clone(),
        }
    }

    /// The port `mcp serve` connects to: `--port`, else `server_port` from
    /// `--config`, the project or the user configuration, else 4040.
    fn served_port(&self, args: &[String], env: &BTreeMap<String, String>, cwd: Option<&Path>) -> u16 {
        if let Some(port) = flag_value(args, "--port").and_then(|v| v.parse().ok()) {
            return port;
        }
        let home = env.get("HOME").map(PathBuf::from).or_else(|| self.home.clone());
        [
            flag_value(args, "--config").map(PathBuf::from),
            cwd.map(|cwd| cwd.join(".mahcode/config.toml")),
            home.map(|home| home.join(".config/mahcode/config.toml")),
        ]
        .into_iter()
        .flatten()
        .find_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            let table = toml::from_str::<toml::Table>(&text).ok()?;
            u16::try_from(table.get("server_port")?.as_integer()?).ok()
        })
        .unwrap_or(4040)
    }

    pub(super) fn is_self(&self, transport: &ServerTransport) -> bool {
        match transport {
            ServerTransport::Http { url, .. } => is_self_url(url, self.port),
            ServerTransport::Stdio { command, args, env, cwd } => {
                let serve = args.windows(2).position(|w| w[0] == "mcp" && w[1] == "serve");
                serve.is_some()
                    && self.is_mahcode(command)
                    && flag_value(args, "--relay").is_none()
                    && self.served_port(args, env, cwd.as_deref()) == self.port
                    && same_dir(&self.data_dir_for(env), &self.data_dir)
            }
            ServerTransport::Unsupported(_) => false,
        }
    }
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().enumerate().find_map(|(i, arg)| {
        if arg == flag {
            args.get(i + 1).map(String::as_str)
        } else {
            arg.strip_prefix(flag)?.strip_prefix('=')
        }
    })
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canonical(a) == canonical(b)
}

/// Drop configs that are this daemon. An entry under the built-in name leaves
/// no status (the built-in row stands for it); others are reported as skipped.
/// Another server using the built-in name is renamed so its tools stay.
pub(super) fn drop_self_references(
    configs: Vec<McpServerConfig>,
    statuses: &mut Vec<McpServerStatus>,
    daemon: Option<&Daemon>,
) -> Vec<McpServerConfig> {
    let builtin = crate::native_mcp::SERVER;
    let mut kept = Vec::with_capacity(configs.len());
    for mut config in configs {
        if daemon.is_some_and(|daemon| daemon.is_self(&config.transport)) {
            if config.name != builtin {
                statuses.push(McpServerStatus {
                    name: config.name,
                    source: config.source,
                    status: SELF_REFERENCE.into(),
                });
            }
            continue;
        }
        if config.name == builtin {
            config.name = format!("{builtin}-external");
        }
        kept.push(config);
    }
    kept
}

/// [`drop_self_references`] for the running daemon.
#[cfg_attr(test, allow(dead_code))]
pub(super) fn without_self(
    (configs, mut statuses): (Vec<McpServerConfig>, Vec<McpServerStatus>),
) -> (Vec<McpServerConfig>, Vec<McpServerStatus>) {
    let daemon = listen_port().map(Daemon::current);
    let configs = drop_self_references(configs, &mut statuses, daemon.as_ref());
    (configs, statuses)
}

/// Whether the user's configuration enables an entry for this daemon in
/// `workspace`. Subagents get the built-in tools only then, which is what
/// they got when the entry was imported.
pub fn self_granted(workspace: &Path) -> bool {
    #[cfg(test)]
    {
        let _ = workspace;
        false
    }
    #[cfg(not(test))]
    {
        let Some(daemon) = listen_port().map(Daemon::current) else {
            return false;
        };
        let trusted = super::config::project_is_trusted(workspace);
        super::config::discover_configs_from_sources(workspace)
            .0
            .iter()
            .any(|c| c.enabled && (!c.project_local || trusted) && daemon.is_self(&c.transport))
    }
}

#[cfg(test)]
#[path = "self_ref_tests.rs"]
mod tests;
