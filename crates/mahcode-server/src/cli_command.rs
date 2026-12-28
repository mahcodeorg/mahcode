//! Windows npm `.cmd` shim unwrapping and shared CLI binary discovery.
//!
//! On Windows, npm global installs create `.cmd` shims (`claude.cmd`,
//! `codex.cmd`, `agy.cmd`). Spawning a `.cmd` file routes arguments through
//! `cmd.exe`, which rejects multi-line arguments (such as `--append-system-prompt`)
//! with `"batch file arguments are invalid"`.
//!
//! This module detects npm `.cmd` / `.bat` shims, extracts the target
//! executable (`.exe`, e.g. `@anthropic-ai/claude-code`'s `bin/claude.exe`) or
//! JS script (`.js`/`.mjs`/`.cjs`, e.g. `@openai/codex`'s `bin/codex.js`)
//! relative to `%dp0%`, and builds a `tokio::process::Command` that runs it
//! directly without `cmd.exe`.

use std::path::{Path, PathBuf};

use tokio::process::Command;

/// Resolved launch target inside an npm `.cmd` / `.bat` shim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShimTarget {
    /// Direct native executable (no `node.exe`, no `cmd.exe`).
    Exe(PathBuf),
    /// JavaScript entry point executed directly via `node.exe <script>`.
    Script { node: PathBuf, script: PathBuf },
}

/// Returns a `Command` ready for spawning `bin`.
///
/// On Unix, returns `Command::new(bin)` unchanged.
/// On Windows, when `bin` is an npm `.cmd` / `.bat` shim whose target `.exe` or
/// JS script (and `node.exe`) can be resolved, bypasses `cmd.exe` completely.
pub(crate) fn command_for(bin: &Path) -> Command {
    #[cfg(windows)]
    if let Some(target) = resolve_npm_cmd_shim(bin) {
        return match target {
            ShimTarget::Exe(exe) => Command::new(exe),
            ShimTarget::Script { node, script } => {
                let mut cmd = Command::new(node);
                cmd.arg(script);
                cmd
            }
        };
    }
    Command::new(bin)
}

/// Parses standard npm-generated `.cmd` / `.bat` shim contents and returns the
/// target `.exe` or `.js`/`.mjs`/`.cjs` path relative to the shim directory
/// (`%dp0%` / `%~dp0`), if found.
///
/// Handles:
/// - `"%_prog%" "%dp0%\node_modules\...\cli.js" %*`
/// - `node "%~dp0\node_modules\...\bin.mjs" %*`
/// - `"%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe" %*`
/// - `endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\...\index.cjs" %*`
#[cfg(test)]
pub(crate) fn parse_npm_cmd_shim(contents: &str) -> Option<String> {
    parse_npm_cmd_shim_entry(contents).map(|(_, target)| target)
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn parse_npm_cmd_shim_entry(contents: &str) -> Option<(Option<String>, String)> {
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || (line.starts_with('@') && line.to_ascii_lowercase().starts_with("@echo"))
        {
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
        if let Some(entry) = extract_dp0_entry(line) {
            return Some(entry);
        }
    }
    None
}

fn extract_dp0_entry(line: &str) -> Option<(Option<String>, String)> {
    let mut targets = Vec::new();
    let mut rest = line;
    while let Some(quote_start) = rest.find('"') {
        let after = &rest[quote_start + 1..];
        let Some(quote_end) = after.find('"') else {
            break;
        };
        let token = &after[..quote_end];
        if let Some(rel) = strip_dp0_prefix(token)
            && is_supported_shim_target(rel)
        {
            targets.push(rel.to_string());
        }
        rest = &after[quote_end + 1..];
    }
    let first = targets.first()?;
    if is_node_exe(first) {
        let script = targets.iter().skip(1).find(|rel| is_js_script(rel))?;
        return Some((Some(first.clone()), script.clone()));
    }
    Some((None, first.clone()))
}

fn is_node_exe(rel: &str) -> bool {
    rel.rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("node.exe"))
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

fn is_exe_target(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".exe")
}

fn is_js_script(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs")
}

fn is_supported_shim_target(rel: &str) -> bool {
    is_exe_target(rel) || is_js_script(rel)
}

/// Resolves a Windows npm `.cmd` / `.bat` shim to either a direct `.exe` or
/// `(node_exe, script_path)`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub(crate) fn resolve_npm_cmd_shim(bin: &Path) -> Option<ShimTarget> {
    if !mahcode_core::platform::is_windows_batch_script(bin) {
        return None;
    }
    let contents = std::fs::read_to_string(bin).ok()?;
    let (bundled_node_rel, rel_target) = parse_npm_cmd_shim_entry(&contents)?;
    let shim_dir = bin.parent()?;
    let target_path = join_shim_relative_path(shim_dir, &rel_target);
    if !target_path.is_file() {
        return None;
    }
    if is_exe_target(&rel_target) {
        return Some(ShimTarget::Exe(target_path));
    }
    let node = bundled_node_rel
        .map(|rel| join_shim_relative_path(shim_dir, &rel))
        .filter(|path| path.is_file())
        .or_else(|| find_node_executable(shim_dir))?;
    Some(ShimTarget::Script {
        node,
        script: target_path,
    })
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

/// Shared search directories for discovering an external CLI binary.
///
/// On Unix, preserves the exact original search order (`PATH`, `~/.local/bin`,
/// `standard_bin_dirs()`). On Windows, uses fresh registry-merged `PATH` plus
/// standard Windows install folders for each engine.
pub(crate) fn engine_search_dirs(engine_name: &str) -> Vec<PathBuf> {
    #[cfg(not(windows))]
    {
        let _ = engine_name;
        let mut dirs = crate::windows_path::fresh_path_dirs();
        if let Some(home) = mahcode_core::platform::home_dir_or_account() {
            dirs.push(home.join(".local/bin"));
        }
        dirs.extend(mahcode_core::platform::standard_bin_dirs());
        dirs
    }
    #[cfg(windows)]
    {
        let mut dirs = crate::windows_path::fresh_path_dirs();
        if let Some(home) = mahcode_core::platform::home_dir_or_account() {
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
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            let local = PathBuf::from(local);
            let programs = local.join("Programs");
            dirs.push(programs.clone());
            match engine_name {
                "agy" => {
                    dirs.push(local.join("agy").join("bin"));
                    dirs.push(local.join("agy"));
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
        dirs.extend(mahcode_core::platform::standard_bin_dirs());
        dirs
    }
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
