//! Skills: small programs the owner installs, which a personal bot runs with the
//! `run_skill` tool. The daemon runs them with the owner's rights, outside the
//! bot's folder lock. What grants a bot the tool is a file only the owner's side
//! writes, `bot-skills/profiles/<bot_id>.toml`; the bot's instructions only tell
//! it what is there. See `docs/plans/personal-bots.md`.

use std::path::{Path, PathBuf};

use crate::AppState;

pub(crate) mod run;
pub(crate) mod tool;

/// Skill, command and argument names: `^[a-z][a-z0-9-]{0,31}$`.
pub(crate) fn valid_name(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `bot-skills` in mahcode's config directory.
#[cfg(not(test))]
pub(crate) fn root(_state: &AppState) -> PathBuf {
    mahcode_agent::discovery::mahcode_config_dir().join("bot-skills")
}

/// Tests never read the real config directory: each names its own.
#[cfg(test)]
pub(crate) fn root(state: &AppState) -> PathBuf {
    let key = std::sync::Arc::as_ptr(&state.db) as usize;
    let roots = TEST_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    roots.get(&key).cloned().unwrap_or_else(|| PathBuf::from("/nonexistent/bot-skills"))
}

#[cfg(test)]
static TEST_ROOTS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<usize, PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

#[cfg(all(test, unix))]
pub(crate) fn set_test_root(state: &AppState, root: &Path) {
    let key = std::sync::Arc::as_ptr(&state.db) as usize;
    TEST_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, root.to_path_buf());
}

/// Whether the owner gave the bot a profile. The file is never opened.
pub(crate) fn has_profile(root: &Path, bot_id: &str) -> bool {
    root.join("profiles").join(format!("{bot_id}.toml")).is_file()
}

/// The program of the installed skill `name`.
pub(crate) fn program(root: &Path, name: &str) -> Option<PathBuf> {
    let path = root.join("bin").join(name);
    (valid_name(name) && executable(&path)).then_some(path)
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(_path: &Path) -> bool {
    false
}

#[cfg(all(test, unix))]
mod test_support;
#[cfg(all(test, unix))]
mod run_tests;
#[cfg(all(test, unix))]
mod tool_tests;
