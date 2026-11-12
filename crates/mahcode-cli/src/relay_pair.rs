//! `mahcode relay pair`: interactive device pairing (design §7.4).
//!
//! Requires a human at a terminal: stdin and stdout must be TTYs and the
//! process must not be a tool subprocess (`MAHCODE_TOOL_PROCESS`). Approval
//! means typing the 6-digit code shown on the device.

use std::io::{BufRead as _, IsTerminal as _, Write as _};

use qrcode::render::unicode::Dense1x2;
use qrcode::{EcLevel, QrCode};
use serde_json::json;

use crate::error::CliError;
use crate::relay_cmd::{DaemonApi, api_error};

/// Refuse to run without a human at a terminal.
pub fn ensure_interactive() -> Result<(), CliError> {
    check_interactive(
        std::env::var_os(mahcode_core::env_scrub::TOOL_PROCESS_ENV).is_some(),
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
    )
}

/// Pure policy behind [`ensure_interactive`].
pub fn check_interactive(tool_process: bool, terminal: bool) -> Result<(), CliError> {
    if tool_process {
        return Err(CliError::Config(
            "refusing to pair from an agent tool process; run `mc relay pair` yourself in a terminal".into(),
        ));
    }
    if !terminal {
        return Err(CliError::Config(
            "`mc relay pair` needs an interactive terminal (stdin and stdout)".into(),
        ));
    }
    Ok(())
}

/// Terminal QR code (EC level M, dense half-blocks, light-on-dark).
pub fn render_qr(link: &str) -> Result<String, CliError> {
    let code = QrCode::with_error_correction_level(link.as_bytes(), EcLevel::M)
        .map_err(|error| CliError::Config(format!("cannot encode QR code: {error}")))?;
    Ok(code
        .render::<Dense1x2>()
        .dark_color(Dense1x2::Light)
        .light_color(Dense1x2::Dark)
        .quiet_zone(true)
        .build())
}

/// Keep only digits of a typed code (`"123 456"` → `"123456"`).
pub fn normalize_sas(input: &str) -> String {
    input.chars().filter(char::is_ascii_digit).collect()
}

async fn read_line(prompt: String) -> Result<String, CliError> {
    tokio::task::spawn_blocking(move || {
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).map(|_| line)
    })
    .await
    .map_err(|error| CliError::Daemon(error.to_string()))?
    .map_err(CliError::Io)
}

/// Run the whole pairing flow against the local daemon.
pub async fn run_pair(api: &DaemonApi) -> Result<(), CliError> {
    let pairing = api
        .ok(
            reqwest::Method::POST,
            "/api/v1/relay/pairings",
            Some(json!({})),
        )
        .await?;
    let text = |key: &str| pairing[key].as_str().unwrap_or_default().to_string();
    let (id, link, approve_key) = (text("pairing_id"), text("link"), text("approve_key"));
    let expires = pairing["expires_at"].as_i64().unwrap_or_default();
    println!("{}", render_qr(&link)?);
    println!(
        "Scan this QR code with the mahcode app to pair it with \"{}\".",
        text("machine_name")
    );
    println!("Or open this link on the device:\n  {link}");
    if let Some(at) = chrono::DateTime::from_timestamp(expires, 0) {
        println!(
            "The code expires at {}.",
            at.with_timezone(&chrono::Local).format("%H:%M:%S")
        );
    }
    println!("Waiting for a device… (Ctrl-C cancels)");
    tokio::select! {
        result = approve_loop(api, &id, &approve_key) => result,
        _ = tokio::signal::ctrl_c() => {
            let _ = api.call(reqwest::Method::DELETE, &format!("/api/v1/relay/pairings/{id}"), None).await;
            Err(CliError::Config("pairing cancelled".into()))
        }
    }
}

async fn approve_loop(api: &DaemonApi, id: &str, approve_key: &str) -> Result<(), CliError> {
    let view = loop {
        let view = api
            .ok(
                reqwest::Method::GET,
                &format!("/api/v1/relay/pairings/{id}?wait=25"),
                None,
            )
            .await?;
        if view["state"] != "waiting" {
            break view;
        }
    };
    if view["state"] != "pending_approval" {
        return Err(CliError::Config(format!(
            "pairing {}",
            view["state"].as_str().unwrap_or("failed")
        )));
    }
    let field = |key: &str| view[key].as_str().unwrap_or("?").to_string();
    println!(
        "\nPair \"{}\" ({})? Fingerprint {}",
        field("device_name"),
        field("platform"),
        field("fingerprint")
    );
    loop {
        let input = read_line(
            "Type the 6-digit code shown on the device to approve, or press Enter to reject: "
                .into(),
        )
        .await?;
        let sas = normalize_sas(&input);
        let approve = !sas.is_empty();
        let body = json!({ "approve_key": approve_key, "approve": approve, "sas": sas });
        let path = format!("/api/v1/relay/pairings/{id}/decision");
        let (status, value) = api.call(reqwest::Method::POST, &path, Some(body)).await?;
        match (status, value["state"].as_str()) {
            (422, _) => {
                let left = value["attempts_left"].as_u64().unwrap_or_default();
                println!("That code does not match the device ({left} attempts left).");
            }
            (200, Some("approved")) => {
                println!("Device paired. It can now reach this machine through the relay.");
                return Ok(());
            }
            (200, Some(state)) => return finish(state),
            _ => return Err(api_error(status, &value)),
        }
    }
}

fn finish(state: &str) -> Result<(), CliError> {
    match state {
        "rejected" => {
            println!("Pairing rejected.");
            Ok(())
        }
        other => Err(CliError::Config(format!("pairing {other}"))),
    }
}
