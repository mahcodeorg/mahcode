//! `mahcode browser …` (optional `browser` feature).

use std::path::{Path, PathBuf};

use mahcode_agent::discovery::mahcode_config_dir;
use mahcode_browser::bridge::BrowserBridge;
use mahcode_browser::extension::{bundled_version, extension_dir, extract, installed_version};
use mahcode_browser::install::{ManifestState, browser_roots, install, manifest_state, uninstall};
use mahcode_browser::protocol::{EXTENSION_ID, socket_dir};
use mahcode_browser::reload::{
    DEFAULT_RELOAD_POLL, DEFAULT_RELOAD_TIMEOUT, format_reload_report, reload_all,
};

use crate::cli::BrowserAction;
use crate::error::CliError;

/// `true` when Chrome launched us as the native host: its only argument is
/// the calling extension's origin.
pub fn is_native_host_launch(args: &[String]) -> bool {
    args.get(1).is_some_and(|arg| arg.starts_with("chrome-extension://"))
}

/// Run the native host on stdio. stdout carries protocol frames only, so
/// nothing else may print there; diagnostics go to stderr, which Chrome
/// keeps in its own log.
pub fn run_native_host() -> Result<(), CliError> {
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(mahcode_browser::host::run_host(
        tokio::io::stdin(),
        tokio::io::stdout(),
        &socket_dir(&mahcode_config_dir()),
        crate::browser_stop::daemon_stop_handler(),
    ))?;
    Ok(())
}

pub async fn handle_browser(action: BrowserAction) -> Result<(), CliError> {
    let config = mahcode_config_dir();
    match action {
        BrowserAction::Install { binary } => cmd_install(&config, binary).await,
        BrowserAction::Uninstall => cmd_uninstall(&config),
        BrowserAction::Doctor => {
            cmd_doctor(&config).await;
            Ok(())
        }
        BrowserAction::Reload => {
            cmd_reload(&config).await;
            Ok(())
        }
        // `main` runs the host before the runtime starts (see `run_native_host`).
        BrowserAction::Host => Err(CliError::Config("`mahcode browser host` must be the whole command".into())),
    }
}

fn home() -> Result<PathBuf, CliError> {
    std::env::home_dir().ok_or_else(|| CliError::Config("cannot locate the home directory".into()))
}

fn current_binary(binary: Option<PathBuf>) -> Result<PathBuf, CliError> {
    let path = match binary {
        Some(path) => path,
        None => std::env::current_exe()?,
    };
    Ok(path.canonicalize()?)
}

async fn cmd_install(config: &Path, binary: Option<PathBuf>) -> Result<(), CliError> {
    let binary = current_binary(binary)?;
    let ext_dir = extension_dir(config);
    let files = extract(&ext_dir)?;
    let sock_dir = socket_dir(config);
    std::fs::create_dir_all(&sock_dir)?;
    println!("Extension {} unpacked to {} ({files} files)", bundled_version(), ext_dir.display());

    let reports = install(&home()?, &binary);
    if reports.is_empty() {
        println!("No Chromium-family browser found (Chrome, Brave, Edge, Arc, Vivaldi, Chromium).");
    }
    for report in &reports {
        match &report.result {
            Ok(()) => println!("  ✓ {:<20} {}", report.browser, report.manifest.display()),
            Err(error) => println!("  ✗ {:<20} {error}", report.browser),
        }
    }

    let bridge = BrowserBridge::new(sock_dir);
    let connected = bridge.browsers().await;
    if !connected.is_empty() {
        println!("\nReloading connected browser extension(s)...");
        let outcomes = reload_all(&bridge, DEFAULT_RELOAD_TIMEOUT, DEFAULT_RELOAD_POLL).await;
        for line in format_reload_report(&outcomes) {
            println!("{line}");
        }
    } else {
        println!(
            "\nNext: open chrome://extensions, turn on Developer mode, click \"Load unpacked\" and pick\n  {}\n\
             The extension id must be {EXTENSION_ID}. Then check with `mahcode browser doctor`.\n\
             Browser tools appear in new agent turns.",
            ext_dir.display()
        );
    }
    Ok(())
}

async fn cmd_reload(config: &Path) {
    let bridge = BrowserBridge::new(socket_dir(config));
    let outcomes = reload_all(&bridge, DEFAULT_RELOAD_TIMEOUT, DEFAULT_RELOAD_POLL).await;
    for line in format_reload_report(&outcomes) {
        println!("{line}");
    }
}

fn cmd_uninstall(config: &Path) -> Result<(), CliError> {
    for path in uninstall(&home()?) {
        println!("removed {}", path.display());
    }
    for dir in [extension_dir(config), socket_dir(config)] {
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
            println!("removed {}", dir.display());
        }
    }
    println!("Remove the extension itself from chrome://extensions.");
    Ok(())
}

async fn cmd_doctor(config: &Path) {
    let binary = current_binary(None).unwrap_or_default();
    println!("binary     {}", binary.display());

    let ext_dir = extension_dir(config);
    match installed_version(&ext_dir) {
        Some(v) if v == bundled_version() => println!("extension  ✓ {v} at {}", ext_dir.display()),
        Some(v) => println!("extension  ✗ unpacked {v}, binary bundles {} — rerun `mahcode browser install`", bundled_version()),
        None => println!("extension  ✗ not unpacked — run `mahcode browser install`"),
    }
    if !socket_dir(config).is_dir() {
        println!("tools      ✗ disabled until `mahcode browser install`");
    }

    let Ok(home) = home() else { return };
    for root in browser_roots(&home).into_iter().filter(|r| r.root.is_dir()) {
        match manifest_state(&root, &binary) {
            ManifestState::Ok => println!("host       ✓ {}", root.name),
            ManifestState::Missing => println!("host       ✗ {} — run `mahcode browser install`", root.name),
            ManifestState::Stale(why) => println!("host       ✗ {} — {why}; rerun `mahcode browser install`", root.name),
        }
    }

    let bridge = BrowserBridge::new(socket_dir(config));
    let browsers = bridge.browsers().await;
    if browsers.is_empty() {
        println!(
            "connected  ✗ none — load the extension (id {EXTENSION_ID}) and click its toolbar icon to reconnect"
        );
    }
    for b in browsers {
        let ping = bridge
            .call_browser(&b, "doctor", "ping", serde_json::json!({}), Default::default())
            .await
            .map(|_| "responds")
            .unwrap_or("does not respond");
        let mut details = vec![
            format!("extension {}", b.info.extension_version),
            format!("pid {}", b.info.pid),
        ];
        if let Some(browser_pid) = b.info.browser_pid {
            details.push(format!("browser_pid {browser_pid}"));
        }
        if let Some(dir) = b.info.user_data_dir.as_deref() {
            details.push(format!("user_data_dir {dir}"));
        }
        println!(
            "connected  ✓ {} {} ({}) {ping}",
            b.info.name,
            b.info.version,
            details.join(", ")
        );
    }
}

#[cfg(test)]
#[path = "browser_cmd_tests.rs"]
mod tests;
