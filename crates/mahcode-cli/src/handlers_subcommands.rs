//! Non-TUI CLI subcommand dispatchers and helpers.

use super::{handle_serve, handle_tui, handle_web};
use crate::cli::{AuthAction, Commands, McpAction};
use crate::config::MahcodeConfig;
use crate::daemon_mgr::open_browser;
use crate::error::CliError;

/// Recognized configuration keys, in file order.
const CONFIG_KEYS: &[&str] = &[
    "default_model",
    "models",
    "default_agent",
    "server_port",
    "server_host",
    "wirellm_url",
    "max_provider_retries",
];

/// Output the resolved configuration in TOML format, or the value of a single
/// key when `key` is given.
pub fn handle_config(key: Option<String>, config: &MahcodeConfig) -> Result<(), CliError> {
    match key.as_deref() {
        None => {
            for (key, value) in config_entries(config) {
                println!("{key} = {value}");
            }
        }
        Some(key) => {
            if !CONFIG_KEYS.contains(&key) {
                return Err(CliError::Config(format!(
                    "unknown configuration key: {key}"
                )));
            }
            println!("{key} = {}", config_value(key, config));
        }
    }
    Ok(())
}

/// TOML literal for a configuration field: quoted strings, bare integers,
/// empty string when unset.
fn config_value(key: &str, config: &MahcodeConfig) -> String {
    match key {
        "default_model" => opt_string(config.default_model.as_deref()),
        "models" => format!("{:?}", config.models.keys().collect::<Vec<_>>()),
        "default_agent" => opt_string(config.default_agent.as_deref()),
        "server_port" => config.server_port().to_string(),
        "server_host" => format!("{:?}", config.server_host()),
        "wirellm_url" => opt_string(config.wirellm_url.as_deref()),
        "max_provider_retries" => config.max_provider_retries().to_string(),
        _ => String::new(),
    }
}

/// `Some("v")` → `"v"` (quoted, TOML-valid); `None` → `""`.
fn opt_string(value: Option<&str>) -> String {
    match value {
        Some(v) => format!("{v:?}"),
        None => "".to_string(),
    }
}

/// All configuration fields as `(key, toml_literal)` pairs, in file order.
fn config_entries(config: &MahcodeConfig) -> Vec<(String, String)> {
    CONFIG_KEYS
        .iter()
        .map(|key| (key.to_string(), config_value(key, config)))
        .collect()
}

/// `MAHCODE_API_TOKEN_FILE` (preferred) or `MAHCODE_API_TOKEN` for `mc tui`.
pub(crate) fn tui_env_token() -> Result<Option<String>, CliError> {
    mahcode_core::secrets::resolve_one("MAHCODE_API_TOKEN")
        .map_err(|error| CliError::Config(error.to_string()))
}

/// Route a resolved [`Commands`] subcommand to its handler.
pub async fn dispatch(command: Commands, config: &MahcodeConfig) -> Result<(), CliError> {
    match command {
        Commands::Run {
            prompt,
            continue_session,
        } => handle_run(prompt, continue_session, config).await,
        Commands::Serve { port, host, .. } => handle_serve(port, host, config).await,
        Commands::Web { port, no_open } => handle_web(port, no_open, config).await,
        Commands::Tui {
            session,
            address,
            token,
            project_dir,
        } => handle_tui(session, address, token, project_dir, config).await,
        Commands::Config { key } => handle_config(key, config),
        Commands::Auth { action } => handle_auth(action).await,
        Commands::Mcp { action } => handle_mcp(action, config).await,
        Commands::RelayServer { host, port, data_dir } => {
            mahcode_server::relay::run_relay_server(&host, port, data_dir)
                .await
                .map_err(CliError::Server)
        }
        Commands::Relay { action } => crate::relay_cmd::handle_relay(action, config).await,
        Commands::Server { action } => crate::service::cmd::handle_server(action, config).await,
        #[cfg(all(unix, feature = "browser"))]
        Commands::Browser { action } => crate::browser_cmd::handle_browser(action).await,
    }
}

/// Persist a user-level project trust decision for project MCP configurations
/// or run the MCP server over standard input/output (JSON-RPC 2.0).
pub async fn handle_mcp(action: McpAction, config: &MahcodeConfig) -> Result<(), CliError> {
    match action {
        McpAction::Serve { relay: Some(name) } => {
            crate::mcp_relay::serve_mcp_over_relay(&name).await
        }
        McpAction::Serve { relay: None } => handle_mcp_serve(config).await,
        McpAction::Pair {
            link,
            name,
            device_name,
        } => crate::mcp_relay::pair_relay_profile(&link, name, device_name).await,
        McpAction::Trust | McpAction::Untrust => {
            let project = std::env::current_dir()
                .map_err(|error| CliError::Config(format!("cannot read current project path: {error}")))?;
            let trusted = matches!(action, McpAction::Trust);
            mahcode_server::mcp_client::set_project_trusted(&project, trusted).map_err(CliError::Config)?;
            if trusted {
                println!(
                    "Trusted project MCP configuration for {}",
                    project.display()
                );
            } else {
                println!(
                    "Untrusted project MCP configuration for {}",
                    project.display()
                );
            }
            Ok(())
        }
    }
}

async fn handle_mcp_serve(config: &MahcodeConfig) -> Result<(), CliError> {
    use std::io::{BufRead, Write};
    crate::handlers::ensure_daemon_running(config, std::time::Duration::from_secs(5))?;
    let host = config.server_host();
    let port = config.server_port();
    let mcp_url = format!("http://{host}:{port}/api/mcp");
    let client = reqwest::Client::new();

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    let mut line = String::new();
    while let Ok(n) = reader.read_line(&mut line) {
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let res = client
                .post(&mcp_url)
                .header("Content-Type", "application/json")
                .body(trimmed.to_string())
                .send()
                .await;

            match res {
                Ok(resp) => {
                    if let Ok(body) = resp.text().await {
                        let _ = writeln!(writer, "{body}");
                        let _ = writer.flush();
                    }
                }
                Err(e) => {
                    let err_json = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": {
                            "code": -32603,
                            "message": format!("failed to proxy to mahcode daemon: {e}")
                        }
                    });
                    let _ = writeln!(writer, "{}", err_json);
                    let _ = writer.flush();
                }
            }
        }
        line.clear();
    }
    Ok(())
}

/// Run one agent turn, or delegate to [`super::handle_tui`] when no prompt is given.
pub async fn handle_run(
    prompt: Option<String>,
    continue_session: Option<String>,
    config: &crate::config::MahcodeConfig,
) -> Result<(), crate::error::CliError> {
    use std::str::FromStr;

    let Some(prompt) = prompt else {
        return super::handle_tui(continue_session, None, None, None, config).await;
    };

    let continued_session = continue_session
        .as_deref()
        .map(|s| {
            mahcode_core::SessionId::from_str(s)
                .map_err(|e| crate::error::CliError::Config(format!("invalid session id '{s}': {e}")))
        })
        .transpose()?;

    super::ensure_daemon_running(config, super::DAEMON_STARTUP_TIMEOUT)?;

    let host = config.server_host();
    let port = config.server_port();
    let base_url = format!("http://{host}:{port}");
    super::validate_model_override(&base_url, config.model_override.as_deref()).await?;
    let ws_url = format!("ws://{host}:{port}/api/ws");
    let session_id = match continued_session {
        Some(session_id) => session_id,
        None => super::create_session_for_current_project(&base_url, &prompt).await?,
    };

    let mut client = mahcode_tui::TuiWsClient::connect(mahcode_tui::WsClientConfig {
        url: ws_url.clone(),
        session_id: Some(session_id),
        ..Default::default()
    })
    .await
    .map_err(|e| {
        crate::error::CliError::Tui(format!("failed to connect to daemon at {ws_url}: {e}"))
    })?;
    client
        .sender()
        .send(run_message_command(session_id, prompt, config));

    if let Ok(Some(mahcode_tui::WsServerMessage::Error { message })) =
        tokio::time::timeout(super::WS_REPLY_TIMEOUT, client.next()).await
    {
        return Err(crate::error::CliError::Daemon(format!(
            "daemon rejected message: {message}"
        )));
    }

    println!(
        "mahcode: message submitted to session {session_id} \
         (attach with `mahcode tui --session {session_id}`)"
    );
    Ok(())
}

pub(super) fn run_message_command(
    session_id: mahcode_core::SessionId,
    content: String,
    config: &crate::config::MahcodeConfig,
) -> mahcode_tui::WsCommand {
    mahcode_tui::WsCommand::SendMessage {
        session_id,
        content,
        message_id: None,
        model: config.selected_model().map(str::to_string),
    }
}

/// Complete the local ChatGPT OAuth lifecycle without changing model config.
pub async fn handle_auth(action: AuthAction) -> Result<(), CliError> {
    let config_dir = mahcode_provider::chatgpt_auth::default_config_dir();
    match action {
        AuthAction::Login => {
            let login = mahcode_provider::chatgpt_auth::begin_login(config_dir)
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "Opening ChatGPT sign-in in your browser. Subscription inference requires the direct-use permission; Business workspace eligibility depends on OpenAI's authorization."
            );
            if open_browser(&login.authorization_url).is_err() {
                return Err(CliError::Daemon("Could not open the sign-in browser. The authorization URL was withheld because it may contain credential hints; rerun `mahcode auth login` after fixing the system browser.".into()));
            }
            login
                .finish()
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "ChatGPT sign-in completed. Add a [models.\"chatgpt/<slug>\"] entry to config to use a model."
            );
            Ok(())
        }
        AuthAction::Status => match mahcode_provider::chatgpt_auth::credential_status(&config_dir)
            .map_err(|error| CliError::Config(error.to_string()))?
        {
            Some((account, true)) => {
                println!(
                    "Connected to ChatGPT as {account}; direct subscription inference is authorized."
                );
                Ok(())
            }
            Some((account, false)) => Err(CliError::Config(format!(
                "{account} is connected but direct subscription inference is not authorized; run `mahcode auth login` again and grant the permission"
            ))),
            None => {
                println!("No ChatGPT account connected. Run `mahcode auth login`.");
                Ok(())
            }
        },
        AuthAction::Models => {
            let models = mahcode_provider::chatgpt_auth::list_models(&config_dir)
                .await
                .map_err(|error| CliError::Config(error.to_string()))?;
            if models.is_empty() {
                println!("No displayable models were returned for this account.");
            } else {
                println!(
                    "Account model catalog only; add a model explicitly to config before use:"
                );
                for model in models {
                    println!("  {}  {}", model.slug, model.display_name);
                }
            }
            Ok(())
        }
        AuthAction::Logout => {
            let removed = mahcode_provider::chatgpt_auth::logout(&config_dir)
                .map_err(|error| CliError::Config(error.to_string()))?;
            println!(
                "{}",
                if removed {
                    "ChatGPT credentials removed."
                } else {
                    "No ChatGPT credentials were saved."
                }
            );
            Ok(())
        }
    }
}
