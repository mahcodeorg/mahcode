//! Integration configuration and WireLLM auto-detection for `mahcode-tui`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// Returns the path to the global user configuration file (`~/.config/mahcode/config.toml`).
pub fn global_config_file_path() -> Option<PathBuf> {
    mahcode_core::platform::config_dir_or_account().map(|dir| dir.join("config.toml"))
}

/// Probes whether a local WireLLM gateway is running at `http://127.0.0.1:8765`.
pub fn probe_local_wirellm() -> bool {
    let addr: SocketAddr = match "127.0.0.1:8765".parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(150)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1:8765\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 256];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => {
            let resp = String::from_utf8_lossy(&buf[..n]);
            resp.contains("200 OK") || resp.contains("wirellm") || resp.contains("OK")
        }
        _ => false,
    }
}

/// Updates `~/.config/mahcode/config.toml` to configure WireLLM.
pub fn configure_wirellm_in_config(url: &str) -> std::io::Result<()> {
    let Some(path) = global_config_file_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut content = std::fs::read_to_string(&path).unwrap_or_default();
    let mut modified = false;

    if !content.contains("wirellm_url") {
        content = format!("wirellm_url = \"{url}\"\n{content}");
        modified = true;
    }
    if !content.contains("default_model") {
        content = format!("default_model = \"wirellm/main\"\n{content}");
        modified = true;
    }
    if !content.contains("[providers.wirellm]") {
        content.push_str(&format!(
            "\n[providers.wirellm]\nbase_url = \"{url}\"\nautoDiscover = true\n"
        ));
        modified = true;
    }
    if !content.contains(r#"models."wirellm/main""#)
        && !content.contains(r#"models.'wirellm/main'"#)
    {
        content.push_str("\n[models.\"wirellm/main\"]\nname = \"WireLLM Main\"\n");
        modified = true;
    }

    if modified || !path.exists() {
        std::fs::write(&path, content)?;
    }
    Ok(())
}

/// Appends a provider section to `~/.config/mahcode/config.toml`.
pub fn append_provider_to_config(
    provider_name: &str,
    base_url: &str,
    api_key: Option<&str>,
) -> std::io::Result<()> {
    let Some(path) = global_config_file_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut content = std::fs::read_to_string(&path).unwrap_or_default();
    let section_header = format!("[providers.{provider_name}]");
    if content.contains(&section_header) {
        return Ok(());
    }

    let mut entry = format!(
        "\n[providers.{provider_name}]\nbase_url = \"{base_url}\"\nautoDiscover = true\n"
    );
    if let Some(key) = api_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            entry.push_str(&format!("api_key = \"{trimmed}\"\n"));
        }
    }
    content.push_str(&entry);
    std::fs::write(&path, content)?;
    Ok(())
}

/// Auto-detects local WireLLM gateway and puts it in the configuration if not already configured.
pub fn auto_detect_and_configure_wirellm_on_disk() -> bool {
    if !probe_local_wirellm() {
        return false;
    }
    let _ = configure_wirellm_in_config("http://127.0.0.1:8765/v1");
    true
}
