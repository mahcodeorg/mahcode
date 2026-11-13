//! `~/.config/mahcode/daemon.env` — the user-level, repo-independent daemon
//! environment used by the OS service.
//!
//! Format: one `KEY=value` per line, `#` comments, optional `export ` prefix
//! and optional matching single/double quotes around the value. The file is
//! read by systemd directly (`EnvironmentFile=`) and rendered into the launchd
//! plist's `EnvironmentVariables`. It must never hold secret values — only
//! paths to secret files (`*_FILE`).
//!
//! Precedence when `mahcode server install` (re)writes the managed keys:
//! explicit process environment at install time > existing `daemon.env` >
//! the current checkout's `local.env`. Unmanaged keys already in
//! `daemon.env` are preserved verbatim.

use std::net::IpAddr;

/// Daemon-relevant keys `install` manages in `daemon.env`.
pub const DAEMON_KEYS: &[&str] = &[
    "MAHCODE_ALLOWED_ORIGINS",
    "MAHCODE_DATA_DIR",
    "MAHCODE_API_TOKEN_FILE",
    "MAHCODE_TRUSTED_PROXIES",
    "PORT",
    "HOST",
];

/// Ordered `KEY=value` entries.
pub type Entries = Vec<(String, String)>;

/// Where a managed key's value came from during a merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Process,
    DaemonEnv,
    LocalEnv,
}

fn valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parse an env file, ignoring blank lines, comments and malformed lines.
pub fn parse(text: &str) -> Entries {
    let mut out: Entries = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !valid_key(key) {
            continue;
        }
        let value = unquote(value.trim());
        set(&mut out, key, value);
    }
    out
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if first == last && (first == b'"' || first == b'\'') {
            return value[1..value.len() - 1].to_string();
        }
    }
    value.to_string()
}

/// Expand `$VAR` / `${VAR}` like the shell does when `local.env` is sourced:
/// earlier entries of the same file first, then `lookup` (process env).
/// Unknown variables expand to the empty string.
pub fn expand_entries(
    entries: &[(String, String)],
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Entries {
    let mut out: Entries = Vec::new();
    for (key, value) in entries {
        let expanded = expand(value, &|name: &str| {
            get(&out, name).map(str::to_string).or_else(|| lookup(name))
        });
        set(&mut out, key, expanded);
    }
    out
}

fn expand(value: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(idx) = rest.find('$') {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 1..];
        let (name, consumed) = if let Some(braced) = after.strip_prefix('{') {
            match braced.find('}') {
                Some(end) => (&braced[..end], end + 2),
                None => ("", 0),
            }
        } else {
            let len = after
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(after.len(), |(i, _)| i);
            (&after[..len], len)
        };
        if name.is_empty() || !valid_key(name) {
            out.push('$');
            rest = after;
        } else {
            out.push_str(&lookup(name).unwrap_or_default());
            rest = &after[consumed..];
        }
    }
    out.push_str(rest);
    out
}

/// Look up `key` in `entries`.
pub fn get<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
    entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Insert or replace `key`, keeping the original position when present.
pub fn set(entries: &mut Entries, key: &str, value: String) {
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(entry) => entry.1 = value,
        None => entries.push((key.to_string(), value)),
    }
}

/// Whether `value` is acceptable for managed `key`. `HOST` must be an IP
/// address or `localhost` (guards against shells exporting `HOST=<hostname>`);
/// `PORT` must be a valid TCP port; everything else must be non-empty.
pub fn acceptable(key: &str, value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.contains('\n') {
        return false;
    }
    match key {
        "HOST" => value == "localhost" || value.parse::<IpAddr>().is_ok(),
        "PORT" => value.parse::<u16>().is_ok_and(|p| p != 0),
        _ => true,
    }
}

/// Merge managed keys: process env > existing daemon.env > local.env.
/// Returns the merged entries and, per managed key that ended up set, its source.
pub fn merge(
    process: &dyn Fn(&str) -> Option<String>,
    existing: &[(String, String)],
    local: &[(String, String)],
) -> (Entries, Vec<(&'static str, Source)>) {
    let mut merged: Entries = existing.to_vec();
    let mut sources = Vec::new();
    for &key in DAEMON_KEYS {
        let candidates = [
            (process(key), Source::Process),
            (get(existing, key).map(str::to_string), Source::DaemonEnv),
            (get(local, key).map(str::to_string), Source::LocalEnv),
        ];
        let chosen = candidates
            .into_iter()
            .find_map(|(value, source)| value.filter(|v| acceptable(key, v)).map(|v| (v, source)));
        if let Some((value, source)) = chosen {
            set(&mut merged, key, value.trim().to_string());
            sources.push((key, source));
        }
    }
    (merged, sources)
}

/// Names that look like they carry a secret value rather than a file path.
pub fn looks_secret(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if upper.ends_with("_FILE") || upper.ends_with("_PATH") {
        return false;
    }
    ["_TOKEN", "_KEY", "_SECRET", "_PASSWORD", "_PASS"]
        .iter()
        .any(|suffix| upper.ends_with(suffix))
}

/// Render entries as a daemon.env file with an explanatory header.
pub fn render(entries: &[(String, String)]) -> String {
    let mut out = String::from(
        "# mahcode daemon environment (used by `mahcode server`).\n\
         # Managed keys are refreshed by `mahcode server install`\n\
         # (precedence: process env > this file > ./local.env). Other keys are kept.\n\
         # Never put secret values here; point *_FILE variables at secret files.\n",
    );
    for (key, value) in entries {
        if value.chars().any(char::is_whitespace) || value.contains('#') {
            out.push_str(&format!("{key}=\"{value}\"\n"));
        } else {
            out.push_str(&format!("{key}={value}\n"));
        }
    }
    out
}

#[cfg(test)]
#[path = "env_file_tests.rs"]
mod tests;
