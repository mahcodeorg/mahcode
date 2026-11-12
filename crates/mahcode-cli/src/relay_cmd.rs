//! `mahcode relay …`: manage remote access through the local daemon API
//! (Phase 12 relay design §6.4, §9). Pairing lives in [`crate::relay_pair`].

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::cli::RelayAction;
use crate::config::MahcodeConfig;
use crate::error::CliError;

/// Thin client for the daemon's `/api/v1/relay/*` routes.
pub struct DaemonApi {
    base: String,
    token: Option<String>,
    client: reqwest::Client,
}

/// Host to dial for a configured bind host (wildcards map to loopback).
pub fn dial_host(host: &str) -> String {
    match host.trim() {
        "0.0.0.0" | "" => "127.0.0.1".into(),
        "::" | "[::]" => "[::1]".into(),
        other if other.contains(':') && !other.starts_with('[') => format!("[{other}]"),
        other => other.into(),
    }
}

impl DaemonApi {
    /// Build from config; uses `MAHCODE_API_TOKEN(_FILE)` when configured.
    pub fn new(config: &MahcodeConfig) -> Result<Self, CliError> {
        let token = mahcode_core::secrets::resolve_one("MAHCODE_API_TOKEN")
            .map_err(|error| CliError::Config(error.to_string()))?
            .filter(|token| !token.trim().is_empty());
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|error| CliError::Daemon(error.to_string()))?;
        let base = format!(
            "http://{}:{}",
            dial_host(&config.server_host()),
            config.server_port()
        );
        Ok(Self {
            base,
            token,
            client,
        })
    }

    /// Call `path` and return `(status, json)`.
    pub async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<(u16, Value), CliError> {
        let mut request = self.client.request(method, format!("{}{path}", self.base));
        if let Some(token) = &self.token {
            request = request.bearer_auth(token.trim());
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|error| CliError::Daemon(format!("cannot reach the daemon: {error}")))?;
        let status = response.status().as_u16();
        Ok((status, response.json().await.unwrap_or(Value::Null)))
    }

    /// Like [`Self::call`] but turns non-2xx answers into errors.
    pub async fn ok(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, CliError> {
        let (status, value) = self.call(method, path, body).await?;
        if (200..300).contains(&status) {
            return Ok(value);
        }
        Err(api_error(status, &value))
    }
}

/// Human-readable error for a failed daemon call.
pub fn api_error(status: u16, value: &Value) -> CliError {
    let code = value["error"].as_str().unwrap_or("error");
    let message = value["message"].as_str().unwrap_or_default();
    let hint = match code {
        "relay_not_configured" => " (run `mc relay connect` first)",
        "relay_offline" => " (the relay tunnel is not online; check `mc relay status`)",
        "api_token_required" | "unauthorized" => {
            " (set MAHCODE_API_TOKEN or MAHCODE_API_TOKEN_FILE)"
        }
        _ => "",
    };
    CliError::Daemon(format!(
        "daemon answered {status} {code}{}{hint}",
        if message.is_empty() {
            String::new()
        } else {
            format!(": {message}")
        }
    ))
}

/// Default machine label: macOS computer name, else the hostname.
pub fn default_machine_name() -> String {
    let run = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|name| !name.is_empty())
    };
    let mac = if cfg!(target_os = "macos") {
        run("scutil", &["--get", "ComputerName"])
    } else {
        None
    };
    mac.or_else(|| run("hostname", &[]))
        .unwrap_or_else(|| "mahcode".into())
}

/// Read a token file (trimmed, non-empty).
pub fn read_token_file(path: &Path) -> Result<String, CliError> {
    let token = std::fs::read_to_string(path)
        .map_err(|error| CliError::Config(format!("cannot read {}: {error}", path.display())))?
        .trim()
        .to_string();
    if token.is_empty() {
        return Err(CliError::Config(format!("{} is empty", path.display())));
    }
    Ok(token)
}

/// Pick a device by exact id or unique case-insensitive name prefix.
pub fn select_device<'a>(devices: &'a [Value], query: &str) -> Result<&'a Value, CliError> {
    if let Some(device) = devices.iter().find(|d| d["id"] == query) {
        return Ok(device);
    }
    let query = query.to_lowercase();
    let matches: Vec<&Value> = devices
        .iter()
        .filter(|d| {
            d["name"]
                .as_str()
                .is_some_and(|name| name.to_lowercase().starts_with(&query))
        })
        .collect();
    match matches.as_slice() {
        [device] => Ok(device),
        [] => Err(CliError::Config(format!(
            "no paired device matches '{query}'"
        ))),
        _ => Err(CliError::Config(format!(
            "'{query}' matches several devices; use the device id"
        ))),
    }
}

fn print_status(status: &Value) {
    let field = |key: &str| status[key].as_str().unwrap_or("-").to_string();
    println!("state:        {}", field("state"));
    println!("relay:        {}", field("relay_url"));
    println!(
        "machine:      {} ({})",
        field("machine_name"),
        field("machine_id")
    );
    println!("daemon key:   {}", field("daemon_key"));
    if let Some(error) = status["last_error"].as_str() {
        println!("last error:   {error}");
    }
}

/// Entry point of `mahcode relay …`.
pub async fn handle_relay(action: RelayAction, config: &MahcodeConfig) -> Result<(), CliError> {
    if let RelayAction::Pair = action {
        crate::relay_pair::ensure_interactive()?;
    }
    crate::daemon_mgr::ensure_daemon_running(config, Duration::from_secs(10))?;
    let api = DaemonApi::new(config)?;
    let (get, post, delete) = (
        reqwest::Method::GET,
        reqwest::Method::POST,
        reqwest::Method::DELETE,
    );
    match action {
        RelayAction::Connect {
            url,
            enroll_token_file,
            name,
        } => {
            let enroll_token = read_token_file(&enroll_token_file)?;
            let name = name.unwrap_or_else(default_machine_name);
            let body = json!({ "relay_url": url, "enroll_token": enroll_token, "name": name });
            api.ok(post, "/api/v1/relay/connect", Some(body)).await?;
            let mut status = Value::Null;
            for _ in 0..20 {
                status = api.ok(get.clone(), "/api/v1/relay/status", None).await?;
                if status["state"] != "connecting" && status["state"] != "disabled" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            print_status(&status);
            println!("\nNext: run `mc relay pair` to add a device.");
        }
        RelayAction::Status => print_status(&api.ok(get, "/api/v1/relay/status", None).await?),
        RelayAction::Disconnect { forget } => {
            api.ok(
                post,
                "/api/v1/relay/disconnect",
                Some(json!({ "forget": forget })),
            )
            .await?;
            println!(
                "{}",
                if forget {
                    "Relay registration and all paired devices removed."
                } else {
                    "Relay tunnel stopped."
                }
            );
        }
        RelayAction::Pair => crate::relay_pair::run_pair(&api).await?,
        RelayAction::Devices => {
            let devices = api.ok(get, "/api/v1/relay/devices", None).await?;
            let devices = devices.as_array().cloned().unwrap_or_default();
            if devices.is_empty() {
                println!("No paired devices.");
            }
            for device in devices {
                let text = |key: &str| device[key].as_str().unwrap_or("-").to_string();
                println!(
                    "{}  {:<24} {:<8} {}  last seen {}",
                    text("id"),
                    text("name"),
                    text("platform"),
                    text("fingerprint"),
                    text("last_seen_at")
                );
            }
        }
        RelayAction::Revoke { device } => {
            let devices = api.ok(get, "/api/v1/relay/devices", None).await?;
            let devices = devices.as_array().cloned().unwrap_or_default();
            let chosen = select_device(&devices, &device)?;
            let id = chosen["id"].as_str().unwrap_or_default().to_string();
            api.ok(delete, &format!("/api/v1/relay/devices/{id}"), None)
                .await?;
            println!(
                "Revoked {} ({id}).",
                chosen["name"].as_str().unwrap_or("device")
            );
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "relay_cmd_tests.rs"]
mod relay_cmd_tests;
