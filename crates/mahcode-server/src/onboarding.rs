//! The daemon's side of the first-launch flow: whether to show it, what the
//! computer is ready to run, and the folder of the first project.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

use crate::db::Database;
use crate::error::ServerError;

/// The preference holding how far the first-launch flow got.
pub(crate) const STATE_KEY: &str = "onboarding";
/// Set on a daemon that was already in use, so the flow never appears there.
const EXISTING: &str = "existing";
pub(crate) const STARTED: &str = "started";
/// The states a client may save.
pub(crate) const CLIENT_STATES: [&str; 3] = [STARTED, "completed", "skipped"];

/// Free models that answer without a key, best first. NVIDIA publishes the
/// terms of both, which is what the flow links to.
const FREE_MODELS: [&str; 2] = [
    "kilo/nvidia/nemotron-3.5-super-vl:free",
    "kilo/nvidia/nemotron-3.5-lightning:free",
];

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Progress {
    pub state: Option<String>,
    /// Whether clients open the flow by themselves.
    pub show: bool,
    pub has_bots: bool,
}

struct Usage {
    projects: bool,
    bots: bool,
    sessions: bool,
}

fn usage(db: &Database) -> Result<Usage, ServerError> {
    Ok(Usage {
        projects: !db.list_projects()?.is_empty(),
        bots: !db.list_bots(None)?.is_empty(),
        sessions: !db.list_sessions(None)?.is_empty(),
    })
}

/// Where the flow stands. A daemon found in use without a saved state is
/// recorded as existing, so emptying it later does not bring the flow up.
/// Called at daemon start and on every read.
pub(crate) fn progress(db: &Database) -> Result<Progress, ServerError> {
    let mut state = db.get_preference(STATE_KEY)?;
    let used = usage(db)?;
    if state.is_none() && (used.projects || used.bots || used.sessions) {
        db.set_preference(STATE_KEY, EXISTING)?;
        state = Some(EXISTING.to_string());
    }
    let show = match state.as_deref() {
        None => true,
        // A project without a bot is the flow stopped half way.
        Some(STARTED) => !used.bots && !used.sessions,
        Some(_) => false,
    };
    Ok(Progress {
        state,
        show,
        has_bots: used.bots,
    })
}

/// Save what a client reports. A finished flow is never reopened by itself.
pub(crate) fn save(db: &Database, state: &str) -> Result<(), ServerError> {
    if !CLIENT_STATES.contains(&state) {
        return Err(ServerError::BadRequest(format!(
            "unknown onboarding state '{state}'"
        )));
    }
    let saved = db.get_preference(STATE_KEY)?;
    if state == STARTED && saved.as_deref().is_some_and(|s| s != STARTED) {
        return Ok(());
    }
    db.set_preference(STATE_KEY, state)
}

/// What is known about a CLI engine on this computer.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EngineStatus {
    Ready,
    SignedOut,
    /// Installed; whether it is signed in cannot be told.
    Installed,
    NotFound,
}

#[derive(Debug, Serialize)]
pub(crate) struct Engine {
    pub id: &'static str,
    pub status: EngineStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_command: Option<String>,
}

/// `claude auth status` prints JSON with `loggedIn`.
pub(crate) fn claude_status(stdout: &str) -> EngineStatus {
    let logged_in = serde_json::from_str::<serde_json::Value>(stdout.trim())
        .ok()
        .and_then(|value| value.get("loggedIn")?.as_bool());
    match logged_in {
        Some(true) => EngineStatus::Ready,
        Some(false) => EngineStatus::SignedOut,
        None => EngineStatus::Installed,
    }
}

/// `codex login status` succeeds when signed in and says "Not logged in" when not.
pub(crate) fn codex_status(success: bool, output: &str) -> EngineStatus {
    if success {
        EngineStatus::Ready
    } else if output.to_ascii_lowercase().contains("not logged in") {
        EngineStatus::SignedOut
    } else {
        EngineStatus::Installed
    }
}

/// Keys Codex works with although `codex login status` may not count them.
const CODEX_KEY_VARS: [&str; 3] = ["CODEX_API_KEY", "OPENAI_API_KEY", "CODEX_ACCESS_TOKEN"];

/// Whether Codex may run without its own sign-in: a key in the environment, or
/// a config that sends it elsewhere than OpenAI's sign-in. `configs` are the
/// `config.toml` texts, highest precedence first. A config that cannot be
/// parsed counts as yes, so a working setup is never called signed out.
pub(crate) fn codex_works_without_login(
    configs: &[String],
    env: impl Fn(&str) -> Option<String>,
) -> bool {
    if CODEX_KEY_VARS
        .iter()
        .any(|name| env(name).is_some_and(|value| !value.trim().is_empty()))
    {
        return true;
    }
    let Ok(configs) = configs
        .iter()
        .map(|text| toml::from_str::<toml::Table>(text))
        .collect::<Result<Vec<_>, _>>()
    else {
        return true;
    };
    let top = |key: &str| configs.iter().find_map(|config| config.get(key));
    let entry = |table: &str, name: &str| {
        configs
            .iter()
            .find_map(|config| config.get(table)?.get(name))
    };
    // Older Codex versions pick a `[profiles.<name>]` with `profile = "<name>"`.
    let profile = top("profile")
        .and_then(toml::Value::as_str)
        .and_then(|name| entry("profiles", name));
    let setting = |key: &str| {
        profile
            .and_then(|profile| profile.get(key))
            .or_else(|| top(key))
            .and_then(toml::Value::as_str)
            .filter(|value| !value.is_empty())
    };
    if setting("openai_base_url").is_some() {
        return true;
    }
    let Some(provider) = setting("model_provider").filter(|id| *id != "openai") else {
        return false;
    };
    // A provider of the user's own needs the OpenAI sign-in only when it says
    // so and brings no credential itself.
    entry("model_providers", provider).is_none_or(|declared| {
        let flag = declared.get("requires_openai_auth");
        flag.and_then(toml::Value::as_bool) != Some(true)
            || ["env_key", "experimental_bearer_token", "auth"]
                .iter()
                .any(|key| declared.get(key).is_some())
    })
}

/// The user's and the system's Codex configs, the user's first. An error means
/// one exists but cannot be read.
fn codex_configs() -> std::io::Result<Vec<String>> {
    let user = crate::codex_discovery::codex_home()
        .filter(|home| !home.as_os_str().is_empty())
        .or_else(|| mahcode_core::platform::home_dir_or_account().map(|home| home.join(".codex")));
    #[cfg(not(windows))]
    let system = Some(PathBuf::from("/etc/codex"));
    #[cfg(windows)]
    let system = std::env::var_os("ProgramData")
        .map(|data| PathBuf::from(data).join("OpenAI").join("Codex"));
    let mut configs = Vec::new();
    for folder in [user, system].into_iter().flatten() {
        match std::fs::read_to_string(folder.join("config.toml")) {
            Ok(text) => configs.push(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(configs)
}

/// Maps [`crate::antigravity_discovery::AntigravityAuthStatus`] to [`EngineStatus`].
pub(crate) fn antigravity_status(
    auth: crate::antigravity_discovery::AntigravityAuthStatus,
) -> EngineStatus {
    match auth {
        crate::antigravity_discovery::AntigravityAuthStatus::SignedIn => EngineStatus::Ready,
        crate::antigravity_discovery::AntigravityAuthStatus::SignedOut => EngineStatus::SignedOut,
        crate::antigravity_discovery::AntigravityAuthStatus::Unknown => EngineStatus::Installed,
    }
}

async fn output_of(mut command: tokio::process::Command) -> Option<std::process::Output> {
    command.stdin(Stdio::null()).kill_on_drop(true);
    tokio::time::timeout(STATUS_TIMEOUT, crate::child_tree::output(&mut command))
        .await
        .ok()?
        .ok()
}

fn engine_login_cmd(
    engine: crate::dispatch_external::ExternalEngineKind,
    bin: &Path,
) -> String {
    crate::dispatch_external::engine_login_command(engine, bin)
}

async fn claude() -> (EngineStatus, Option<String>) {
    let Some(binary) = crate::dispatch_external::find_claude_binary() else {
        return (EngineStatus::NotFound, None);
    };
    let login_cmd = engine_login_cmd(crate::dispatch_external::ExternalEngineKind::ClaudeCode, &binary);
    let mut command = crate::cli_command::command_for(&binary);
    let _ = crate::claude_auth::reload_oauth_token().await;
    crate::claude_auth::apply(&mut command).await;
    command.args(["auth", "status"]);
    let status = output_of(command)
        .await
        .map_or(EngineStatus::Installed, |out| {
            claude_status(&String::from_utf8_lossy(&out.stdout))
        });
    (status, Some(login_cmd))
}

async fn codex() -> (EngineStatus, Option<String>) {
    let Some(binary) = crate::codex_discovery::find_codex_binary() else {
        return (EngineStatus::NotFound, None);
    };
    let login_cmd = engine_login_cmd(crate::dispatch_external::ExternalEngineKind::Codex, &binary);
    let mut command = crate::cli_command::command_for(&binary);
    command.args(["login", "status"]);
    let status = output_of(command)
        .await
        .map_or(EngineStatus::Installed, |out| {
            let text = [out.stdout, out.stderr].concat();
            codex_status(out.status.success(), &String::from_utf8_lossy(&text))
        });
    let without_login = status == EngineStatus::SignedOut
        && codex_configs().map_or(true, |configs| {
            codex_works_without_login(&configs, |name| std::env::var(name).ok())
        });
    let status = if without_login {
        EngineStatus::Installed
    } else {
        status
    };
    (status, Some(login_cmd))
}

/// Checks `agy login --status` (fresh, never cached) to tell Ready vs SignedOut.
async fn antigravity() -> (EngineStatus, Option<String>) {
    let Some(binary) = crate::antigravity_discovery::find_agy_binary() else {
        return (EngineStatus::NotFound, None);
    };
    let login_cmd = engine_login_cmd(crate::dispatch_external::ExternalEngineKind::Antigravity, &binary);
    let auth = crate::antigravity_discovery::antigravity_auth_status_uncached(&binary).await;
    (antigravity_status(auth), Some(login_cmd))
}

/// Checks the current status of a single CLI engine (uncached).
pub(crate) async fn engine_status_for(
    engine: crate::dispatch_external::ExternalEngineKind,
) -> EngineStatus {
    match engine {
        crate::dispatch_external::ExternalEngineKind::ClaudeCode => claude().await.0,
        crate::dispatch_external::ExternalEngineKind::Codex => codex().await.0,
        crate::dispatch_external::ExternalEngineKind::Antigravity => {
            crate::antigravity_discovery::clear_antigravity_auth_cache();
            antigravity().await.0
        }
    }
}

pub(crate) async fn engines() -> Vec<Engine> {
    // Always re-check auth state when the setup screen refreshes ("Check again").
    crate::antigravity_discovery::clear_antigravity_auth_cache();
    let ((claude_status, claude_cmd), (codex_status, codex_cmd), (agy_status, agy_cmd)) =
        tokio::join!(claude(), codex(), antigravity());
    vec![
        Engine {
            id: "claude-code",
            status: claude_status,
            login_command: claude_cmd,
        },
        Engine {
            id: "codex",
            status: codex_status,
            login_command: codex_cmd,
        },
        Engine {
            id: "antigravity",
            status: agy_status,
            login_command: agy_cmd,
        },
    ]
}

/// The free models the daemon lists, best first.
pub(crate) fn free_models(listed: impl Fn(&str) -> bool) -> Vec<String> {
    FREE_MODELS
        .into_iter()
        .filter(|id| listed(id))
        .map(str::to_string)
        .collect()
}

pub(crate) fn home_dir() -> Result<PathBuf, ServerError> {
    std::env::home_dir().ok_or_else(|| ServerError::BadRequest("no home folder".into()))
}

#[derive(Debug, Serialize)]
pub(crate) struct Folder {
    pub name: String,
    pub path: String,
    pub git: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Listing {
    pub path: String,
    pub parent: Option<String>,
    pub git: bool,
    pub folders: Vec<Folder>,
    pub truncated: bool,
}

const MAX_FOLDERS: usize = 500;

fn is_git(path: &Path) -> bool {
    path.join(".git").exists()
}

pub(crate) use mahcode_core::platform::strip_verbatim_prefix;
#[cfg(test)]
pub(crate) use mahcode_core::platform::strip_verbatim_str;

#[cfg(windows)]
fn list_drive_roots() -> Listing {
    let folders = (b'A'..=b'Z')
        .filter_map(|letter| {
            let root = format!("{}:\\", letter as char);
            let path = PathBuf::from(&root);
            path.exists().then(|| Folder {
                name: root.clone(),
                path: root,
                git: false,
            })
        })
        .collect();
    Listing {
        path: String::new(),
        parent: None,
        git: false,
        folders,
        truncated: false,
    }
}

/// The visible folders inside `path`.
pub(crate) fn list_folders(path: &Path) -> Result<Listing, ServerError> {
    #[cfg(windows)]
    if path.as_os_str().is_empty() {
        return Ok(list_drive_roots());
    }
    let path = strip_verbatim_prefix(path.to_path_buf());
    let entries = std::fs::read_dir(&path).map_err(|error| folder_error(&path, &error))?;
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') {
                return None;
            }
            let file_type = entry.file_type().ok()?;
            let is_dir = if file_type.is_symlink() {
                entry.path().is_dir()
            } else {
                file_type.is_dir()
            };
            is_dir.then(|| (name, entry.path()))
        })
        .collect();
    dirs.sort_by_key(|(name, _)| name.to_lowercase());
    let truncated = dirs.len() > MAX_FOLDERS;
    dirs.truncate(MAX_FOLDERS);
    let folders = dirs
        .into_iter()
        .map(|(name, entry_path)| {
            let entry_path = strip_verbatim_prefix(entry_path);
            Folder {
                git: is_git(&entry_path),
                path: entry_path.to_string_lossy().into_owned(),
                name,
            }
        })
        .collect();
    let parent = match path.parent() {
        Some(p) => Some(
            strip_verbatim_prefix(p.to_path_buf())
                .to_string_lossy()
                .into_owned(),
        ),
        #[cfg(windows)]
        None => Some(String::new()),
        #[cfg(not(windows))]
        None => None,
    };
    Ok(Listing {
        path: path.to_string_lossy().into_owned(),
        parent,
        git: is_git(&path),
        folders,
        truncated,
    })
}

fn folder_error(path: &Path, error: &std::io::Error) -> ServerError {
    let path = path.display();
    ServerError::BadRequest(match error.kind() {
        std::io::ErrorKind::NotFound => format!("There is no folder at {path}."),
        std::io::ErrorKind::PermissionDenied => format!("mahcode may not open {path}."),
        std::io::ErrorKind::NotADirectory => format!("{path} is a file, not a folder."),
        _ => format!("Could not open {path}: {error}"),
    })
}

/// An existing folder as typed, `~` expanded, as an absolute real path.
pub(crate) fn existing_folder(typed: &str, home: &Path) -> Result<PathBuf, ServerError> {
    let typed = typed.trim();
    let path = if typed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = typed.strip_prefix("~/").or_else(|| typed.strip_prefix(r"~\")) {
        home.join(rest.trim_start_matches(['/', '\\']))
    } else {
        PathBuf::from(typed)
    };
    if !path.is_absolute() {
        return Err(ServerError::BadRequest(
            "Enter the full path of the folder, starting with /, ~, or a drive letter.".into(),
        ));
    }
    let real = path
        .canonicalize()
        .map_err(|error| folder_error(&path, &error))?;
    if !real.is_dir() {
        return Err(ServerError::BadRequest(format!(
            "{} is a file, not a folder.",
            path.display()
        )));
    }
    Ok(strip_verbatim_prefix(real))
}

/// A folder name from a project name.
pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(40).collect();
    if out.is_empty() {
        "project".into()
    } else {
        out
    }
}

/// Make a new, empty folder under `root`, never reusing one with content.
pub(crate) fn new_folder(root: &Path, name: &str) -> Result<PathBuf, ServerError> {
    let base = slug(name);
    std::fs::create_dir_all(root).map_err(|error| folder_error(root, &error))?;
    for n in 1..100 {
        let candidate = root.join(if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        });
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let empty =
                    std::fs::read_dir(&candidate).is_ok_and(|mut entries| entries.next().is_none());
                if empty {
                    return Ok(candidate);
                }
            }
            Err(error) => return Err(folder_error(&candidate, &error)),
        }
    }
    Err(ServerError::BadRequest(format!(
        "Too many folders are already named {base}."
    )))
}

/// Start git in a folder mahcode made, so changes can be reviewed. Best effort.
pub(crate) async fn git_init(path: &Path) -> bool {
    let mut command = tokio::process::Command::new("git");
    command.arg("init").current_dir(path);
    output_of(command)
        .await
        .is_some_and(|out| out.status.success())
}

pub(crate) fn has_git(path: &Path) -> bool {
    path.ancestors().any(is_git)
}

#[cfg(test)]
#[path = "onboarding_tests.rs"]
mod tests;
