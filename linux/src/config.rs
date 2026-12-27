use std::env;
use std::fs;
use std::path::PathBuf;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub url: String,
    pub inspector: bool,
    pub new_window: bool,
    pub show_help: bool,
    pub show_version: bool,
}

pub fn help_text() -> &'static str {
    "mahcode-gui — thin native Linux WebKitGTK client for mahcode\n\
     \n\
     Usage: mahcode-gui [OPTIONS]\n\
     \n\
     Options:\n\
       --url <URL>     Target mahcode URL (default: MAHCODE_URL or daemon host/port)\n\
       --inspector     Enable WebKit Web Inspector (also MAHCODE_WEB_INSPECTOR=1)\n\
       --new-window    Open a separate window instead of focusing an existing one\n\
       -V, --version   Print version and exit\n\
       -h, --help      Print help and exit\n\
     \n\
     Blank or broken window? Start with WEBKIT_DISABLE_DMABUF_RENDERER=1\n\
     (slower, but does not use the GPU to draw). 0 forces the GPU path.\n"
}

pub fn load_config() -> Result<AppConfig, String> {
    let daemon_env = read_daemon_env();
    let default_url = resolve_default_url(
        env::var("MAHCODE_URL").ok().as_deref(),
        env::var("HOST").ok().as_deref(),
        env::var("PORT").ok().as_deref(),
        daemon_env.as_deref(),
    );
    let default_inspector = env::var("MAHCODE_WEB_INSPECTOR")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    parse_args(env::args().skip(1), default_url, default_inspector)
}

pub fn parse_args<I>(
    args: I,
    default_url: String,
    default_inspector: bool,
) -> Result<AppConfig, String>
where
    I: IntoIterator<Item = String>,
{
    let mut cfg = AppConfig {
        url: default_url,
        inspector: default_inspector,
        new_window: false,
        show_help: false,
        show_version: false,
    };

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => cfg.show_help = true,
            "-V" | "--version" => cfg.show_version = true,
            "--inspector" => cfg.inspector = true,
            "--new-window" => cfg.new_window = true,
            "--url" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --url".to_string())?;
                cfg.url = validate_start_url(&value)?;
                cfg.new_window = true;
            }
            other => {
                if let Some(value) = other.strip_prefix("--url=") {
                    cfg.url = validate_start_url(value)?;
                    cfg.new_window = true;
                } else {
                    return Err(format!("unknown argument: {other}"));
                }
            }
        }
    }

    cfg.url = validate_start_url(&cfg.url)?;
    Ok(cfg)
}

pub fn validate_start_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(trimmed.to_string())
    } else {
        Err(format!(
            "invalid URL '{trimmed}': expected http:// or https://"
        ))
    }
}

pub fn resolve_default_url(
    env_url: Option<&str>,
    env_host: Option<&str>,
    env_port: Option<&str>,
    daemon_env_text: Option<&str>,
) -> String {
    if let Some(url) = env_url.map(str::trim).filter(|s| !s.is_empty()) {
        return url.to_string();
    }

    let file_host = daemon_env_text.and_then(|t| read_env_key(t, "HOST"));
    let file_port = daemon_env_text.and_then(|t| read_env_key(t, "PORT"));

    let raw_host = env_host
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(file_host.as_deref())
        .unwrap_or("127.0.0.1");
    let host = normalize_connect_host(raw_host);

    let port = env_port
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(file_port.as_deref())
        .unwrap_or("4040");

    format!("http://{host}:{port}")
}

fn normalize_connect_host(host: &str) -> String {
    match host {
        "0.0.0.0" => "127.0.0.1".to_string(),
        "::" | "[::]" => "[::1]".to_string(),
        other if other.contains(':') && !other.starts_with('[') => format!("[{other}]"),
        other => other.to_string(),
    }
}

fn read_env_key(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            let unquoted = v.trim().trim_matches('"').trim_matches('\'').trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

fn read_daemon_env() -> Option<String> {
    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    fs::read_to_string(config_home.join("mahcode").join("daemon.env")).ok()
}

pub fn webkit_data_dir() -> PathBuf {
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    data_home.join("mahcode").join("webkit")
}

pub fn icon_candidate_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(data_home) = env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        paths.push(data_home.join("icons/hicolor/256x256/apps/mahcode.png"));
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        paths.push(home.join(".local/share/icons/hicolor/256x256/apps/mahcode.png"));
    }
    // Where a Linux package puts it.
    paths.push(PathBuf::from("/usr/share/icons/hicolor/256x256/apps/mahcode.png"));
    paths
}
