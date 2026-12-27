//! Windows npm `.cmd` shim unwrapping and shared CLI binary discovery.
//!
//! On Windows, npm global installs create `.cmd` shims (`claude.cmd`,
//! `codex.cmd`, `agy.cmd`). Spawning a `.cmd` file routes arguments through
//! `cmd.exe`, which rejects multi-line arguments (such as `--append-system-prompt`)
//! with `"batch file arguments are invalid"`.
//!
//! This module detects npm `.cmd` / `.bat` shims, extracts the target JS script
//! relative to `%dp0%`, locates `node.exe`, and builds a
//! `tokio::process::Command` that runs `node.exe <script>` directly without
//! `cmd.exe`.

use std::path::{Path, PathBuf};

use tokio::process::Command;

/// Returns a `Command` ready for spawning `bin`.
///
/// On Unix, returns `Command::new(bin)` unchanged.
/// On Windows, when `bin` is an npm `.cmd` / `.bat` shim whose target JS
/// script and `node.exe` can be resolved, returns `Command::new(node_exe)`
/// with the script path pre-appended as the first argument so `cmd.exe` is
/// bypassed completely.
pub(crate) fn command_for(bin: &Path) -> Command {
    #[cfg(windows)]
    if let Some((node_exe, script)) = resolve_npm_cmd_shim(bin) {
        let mut cmd = Command::new(node_exe);
        cmd.arg(script);
        return cmd;
    }
    Command::new(bin)
}

/// Parses standard npm-generated `.cmd` / `.bat` shim contents and returns the
/// target JS script path relative to the shim directory (`%dp0%`), if found.
///
/// Handles both:
/// - `"%_prog%" "%dp0%\node_modules\...\cli.js" %*`
/// - `node "%~dp0\node_modules\...\bin.mjs" %*`
/// - `endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\...\index.cjs" %*`
pub(crate) fn parse_npm_cmd_shim(contents: &str) -> Option<String> {
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('@') && line.to_ascii_lowercase().starts_with("@echo") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        // Skip metadata/setup lines that merely define variables or check paths.
        if lower.starts_with("set ")
            || lower.starts_with("if ")
            || lower.starts_with("rem ")
            || lower.starts_with("::")
            || lower.starts_with("goto ")
        {
            continue;
        }
        if let Some(script) = extract_dp0_script(line) {
            return Some(script);
        }
    }
    None
}

fn extract_dp0_script(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(quote_start) = rest.find('"') {
        let after = &rest[quote_start + 1..];
        let Some(quote_end) = after.find('"') else {
            break;
        };
        let token = &after[..quote_end];
        if let Some(rel) = strip_dp0_prefix(token)
            && is_js_script(rel)
        {
            return Some(rel.to_string());
        }
        rest = &after[quote_end + 1..];
    }
    None
}

fn strip_dp0_prefix(token: &str) -> Option<&str> {
    let lower = token.to_ascii_lowercase();
    for prefix in ["%dp0%\\", "%dp0%/", "%~dp0\\", "%~dp0/", "%dp0%", "%~dp0"] {
        if lower.starts_with(prefix) {
            let trimmed = token[prefix.len()..].trim_start_matches(['\\', '/']);
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn is_js_script(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs")
}

/// Resolves a Windows npm `.cmd` / `.bat` shim to `(node_exe, script_path)`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn resolve_npm_cmd_shim(bin: &Path) -> Option<(PathBuf, PathBuf)> {
    if !mahcode_core::platform::is_windows_batch_script(bin) {
        return None;
    }
    let contents = std::fs::read_to_string(bin).ok()?;
    let rel_script = parse_npm_cmd_shim(&contents)?;
    let shim_dir = bin.parent()?;
    let script_path = join_shim_relative_path(shim_dir, &rel_script);
    if !script_path.is_file() {
        return None;
    }
    let node_exe = find_node_executable(shim_dir)?;
    Some((node_exe, script_path))
}

fn join_shim_relative_path(shim_dir: &Path, rel: &str) -> PathBuf {
    let mut path = shim_dir.to_path_buf();
    for part in rel.split(['\\', '/']) {
        if !part.is_empty() && part != "." {
            path.push(part);
        }
    }
    path
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn find_node_executable(shim_dir: &Path) -> Option<PathBuf> {
    let mut dirs = vec![shim_dir.to_path_buf()];
    dirs.extend(crate::windows_path::fresh_path_dirs());
    #[cfg(windows)]
    {
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(root) = std::env::var_os(var).filter(|v| !v.is_empty()) {
                dirs.push(PathBuf::from(root).join("nodejs"));
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(local).join("Programs").join("nodejs"));
        }
    }
    mahcode_core::platform::find_executable_preferring_native("node", dirs)
}

/// Shared search directories for discovering an external CLI binary,
/// including standard user/global folders on Windows and Unix.
pub(crate) fn engine_search_dirs(engine_name: &str) -> Vec<PathBuf> {
    let mut dirs = crate::windows_path::fresh_path_dirs();
    let home = mahcode_core::platform::home_dir_or_account();
    if let Some(home) = &home {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        match engine_name {
            "agy" => {
                dirs.push(home.join(".antigravity").join("bin"));
            }
            "claude" => {
                dirs.push(home.join(".claude").join("local"));
            }
            _ => {}
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            let local = PathBuf::from(local);
            let programs = local.join("Programs");
            dirs.push(programs.clone());
            match engine_name {
                "agy" => {
                    dirs.push(local.join("Antigravity").join("bin"));
                    dirs.push(local.join("Antigravity"));
                    dirs.push(programs.join("Antigravity").join("bin"));
                    dirs.push(programs.join("Antigravity"));
                }
                "codex" => {
                    dirs.push(local.join("Codex").join("bin"));
                    dirs.push(local.join("Codex"));
                    dirs.push(programs.join("Codex").join("bin"));
                    dirs.push(programs.join("Codex"));
                }
                "claude" => {
                    dirs.push(local.join("AnthropicClaude").join("bin"));
                    dirs.push(programs.join("Claude").join("bin"));
                }
                _ => {}
            }
        }
    }
    dirs.extend(mahcode_core::platform::standard_bin_dirs());
    dirs
}

/// Discovers `engine_name` (checking `env_override` first), searching fresh
/// `PATH` plus standard install folders and preferring native `.exe` over npm
/// `.cmd` / `.bat` shims on Windows.
pub(crate) fn find_engine_binary(env_override: &str, engine_name: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(env_override) {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    let dirs = engine_search_dirs(engine_name);
    mahcode_core::platform::find_executable_preferring_native(engine_name, dirs)
}

#[cfg(test)]
#[path = "cli_command_tests.rs"]
mod tests;
