//! The external MCP servers of one turn, re-read while the turn runs.
//!
//! Connections are kept, so a server is not restarted by a refresh. A refresh
//! re-reads the configuration (new, changed and removed servers, with the same
//! trust rule), and re-lists the tools of servers that announced a change or,
//! for a search or a miss, whose listing has aged.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mahcode_core::tool::{AsyncTool, BoxFuture};
use mahcode_core::tool_deferral::{Refresh, ToolSource};
use serde_json::Value;

use super::config::{McpServerConfig, ServerTransport, discover_configs, project_is_trusted};
use super::transport::{ListChanged, McpConnection};
use super::{BLOCKED_UNTIL_TRUSTED, McpServerStatus, debug, remote_tool, warn};

/// How often a search, and separately a miss, may re-list unchanged servers.
const MIN_INTERVAL: Duration = Duration::from_secs(2);

struct Server {
    config: McpServerConfig,
    /// `None` after a failed connection.
    live: Option<(Arc<tokio::sync::Mutex<McpConnection>>, ListChanged)>,
    tools: Vec<Arc<dyn AsyncTool>>,
    status: McpServerStatus,
}

#[derive(Default)]
struct State {
    servers: BTreeMap<String, Server>,
    /// Rows of declarations that cannot be connected.
    notes: Vec<McpServerStatus>,
    listed: Option<Instant>,
    missed: Option<Instant>,
}

/// The live external MCP tools of a workspace.
pub struct LiveMcpSource {
    workspace: PathBuf,
    min_interval: Duration,
    state: tokio::sync::Mutex<State>,
    current: Mutex<(Vec<Arc<dyn AsyncTool>>, Vec<McpServerStatus>)>,
}

fn status(config: &McpServerConfig, text: impl Into<String>) -> McpServerStatus {
    McpServerStatus { name: config.name.clone(), source: config.source.clone(), status: text.into() }
}

fn connected(count: usize) -> String {
    format!("connected; discovered {count} tools")
}

fn tools_of(
    name: &str,
    definitions: &[Value],
    connection: &Arc<tokio::sync::Mutex<McpConnection>>,
) -> Vec<Arc<dyn AsyncTool>> {
    definitions.iter().filter_map(|d| remote_tool(name, d, connection)).collect()
}

async fn open(config: McpServerConfig, blocked: bool) -> Server {
    let mut server = Server {
        status: status(&config, BLOCKED_UNTIL_TRUSTED),
        config,
        live: None,
        tools: Vec::new(),
    };
    if blocked {
        return server;
    }
    if !server.config.enabled {
        server.status.status = "disabled".into();
        return server;
    }
    match McpConnection::connect(&server.config).await {
        Ok((connection, definitions)) => {
            let changed = connection.list_changed();
            let connection = Arc::new(tokio::sync::Mutex::new(connection));
            server.tools = tools_of(&server.config.name, &definitions, &connection);
            server.status.status = connected(server.tools.len());
            server.live = Some((connection, changed));
        }
        Err(error) => {
            warn!(server = %server.config.name, source = %server.config.source, error = %error, "MCP server discovery failed");
            server.status.status = format!("unavailable: {error}");
        }
    }
    server
}

/// Re-list a connected server. `false` when its connection is gone.
async fn relist(server: &mut Server) -> bool {
    let Some((connection, changed)) = &server.live else {
        return true;
    };
    // A call in flight keeps the connection; the old list stands until later.
    let Ok(mut guard) = connection.try_lock() else {
        return true;
    };
    changed.store(false, Ordering::Relaxed);
    let Ok(definitions) = guard.list_tools().await else {
        return false;
    };
    drop(guard);
    server.tools = tools_of(&server.config.name, &definitions, connection);
    server.status.status = connected(server.tools.len());
    true
}

impl LiveMcpSource {
    /// Read the configuration and connect.
    pub async fn connect(workspace: &Path) -> Arc<Self> {
        Self::connect_with(workspace, MIN_INTERVAL).await
    }

    pub(crate) async fn connect_with(workspace: &Path, min_interval: Duration) -> Arc<Self> {
        let source = Arc::new(Self {
            workspace: workspace.to_path_buf(),
            min_interval,
            state: Default::default(),
            current: Default::default(),
        });
        let mut state = source.state.lock().await;
        source.reconcile(&mut state, false).await;
        state.listed = Some(Instant::now());
        source.publish(&state);
        drop(state);
        for row in source.statuses() {
            debug!(server = %row.name, source = %row.source, status = %row.status, "MCP discovery status");
        }
        source
    }

    pub fn statuses(&self) -> Vec<McpServerStatus> {
        self.current.lock().expect("MCP source lock poisoned").1.clone()
    }

    /// Apply the configuration: drop removed servers, (re)connect new and
    /// changed ones, and failed ones when `retry`.
    async fn reconcile(&self, state: &mut State, retry: bool) {
        let (mut configs, notes) = discover_configs(&self.workspace);
        state.notes = notes;
        let trusted = project_is_trusted(&self.workspace);
        for config in &mut configs {
            if let ServerTransport::Stdio { cwd, .. } = &mut config.transport
                && cwd.is_none()
            {
                *cwd = Some(self.workspace.clone());
            }
        }
        state.servers.retain(|name, _| configs.iter().any(|c| &c.name == name));
        for config in configs {
            let blocked = config.project_local && !trusted;
            let keep = state.servers.get(&config.name).is_some_and(|server| {
                server.config == config
                    && blocked == (server.status.status == BLOCKED_UNTIL_TRUSTED)
                    && !(retry && server.live.is_none())
            });
            if !keep {
                state.servers.insert(config.name.clone(), open(config, blocked).await);
            }
        }
    }

    fn publish(&self, state: &State) {
        let tools = state.servers.values().flat_map(|s| s.tools.iter().cloned()).collect();
        let statuses = state
            .notes
            .iter()
            .cloned()
            .chain(state.servers.values().map(|s| s.status.clone()))
            .collect();
        *self.current.lock().expect("MCP source lock poisoned") = (tools, statuses);
    }

    async fn update(&self, reason: Refresh) {
        let mut state = self.state.lock().await;
        let aged = |at: Option<Instant>| at.is_none_or(|at| at.elapsed() >= self.min_interval);
        let relist_all = match reason {
            Refresh::Call => false,
            Refresh::Search => aged(state.listed),
            Refresh::Miss => aged(state.missed),
        };
        if reason == Refresh::Miss && relist_all {
            state.missed = Some(Instant::now());
        }
        self.reconcile(&mut state, reason == Refresh::Miss && relist_all).await;
        let mut gone = Vec::new();
        for (name, server) in &mut state.servers {
            let announced = server.live.as_ref().is_some_and(|(_, changed)| changed.load(Ordering::Relaxed));
            if (relist_all || announced) && !relist(server).await {
                gone.push(name.clone());
            }
        }
        for name in gone {
            if let Some(server) = state.servers.remove(&name) {
                state.servers.insert(name, open(server.config, false).await);
            }
        }
        if relist_all {
            state.listed = Some(Instant::now());
        }
        self.publish(&state);
    }
}

impl ToolSource for LiveMcpSource {
    fn snapshot(&self) -> Vec<Arc<dyn AsyncTool>> {
        self.current.lock().expect("MCP source lock poisoned").0.clone()
    }

    fn refresh<'a>(&'a self, reason: Refresh) -> BoxFuture<'a, Vec<Arc<dyn AsyncTool>>> {
        Box::pin(async move {
            self.update(reason).await;
            self.snapshot()
        })
    }
}
