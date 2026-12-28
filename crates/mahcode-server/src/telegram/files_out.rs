//! Which files a bot may send, and reading them.
//!
//! This sends data off the machine, so only regular files inside the bot's
//! project and workspaces or mahcode's attachment directory pass, judged after
//! resolving symlinks, and never anything that looks like a secret. The bytes
//! checked (and shown for approval) are the bytes sent.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mahcode_core::tool::{
    PermissionCapability, PermissionDecision, PermissionRequest, ToolPermissionService,
};
use mahcode_core::{MessageId, PermissionMode};
use tokio::io::AsyncReadExt as _;

use super::TelegramHandle;
use super::files_in::safe_name;
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes::AppState;
use crate::routes_attachments::sniff_image;

pub(super) const MAX_FILES: usize = 10;
const MAX_FILE: u64 = 50 * 1024 * 1024;
const MAX_PHOTO: u64 = 10 * 1024 * 1024;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(600);

/// A checked file, already read.
pub(super) struct Outgoing {
    pub name: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub photo: bool,
}

/// Directories that hold credentials, wherever they are.
const SECRET_DIRS: [&str; 8] = [
    ".ssh", ".aws", ".gnupg", ".git", ".kube", ".docker", ".mc", ".azure",
];
/// Directories under `.config` that hold tokens.
const SECRET_CONFIGS: [&str; 3] = ["mahcode", "gh", "gcloud"];
const SECRET_NAMES: [&str; 14] = [
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    ".pgpass",
    "credentials",
    "credentials.json",
    ".credentials.json",
    "auth.json",
    "token",
    "secrets.json",
    "secrets.toml",
    "secrets.yaml",
];
const SECRET_EXTENSIONS: [&str; 14] = [
    "pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "token", "db", "sqlite", "sqlite3",
    "db-wal", "db-shm", "env",
];

/// Whether a file of this name is refused.
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
    name.starts_with(".env")
        || (name.starts_with("id_") && !name.ends_with(".pub"))
        || SECRET_NAMES.contains(&name.as_str())
        || SECRET_EXTENSIONS.contains(&extension)
}

fn secret_content(bytes: &[u8], tokens: &[String]) -> bool {
    let holds = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    bytes.starts_with(b"SQLite format 3\0")
        || holds(b"PRIVATE KEY-----")
        || holds(b"PRIVATE KEY BLOCK-----")
        || tokens.iter().any(|t| holds(t.as_bytes()))
}

struct Policy {
    /// Resolved directories files may come from.
    roots: Vec<PathBuf>,
    /// A personal bot allowed to use files elsewhere.
    anywhere: bool,
    /// A locked personal bot: the opened file must be the checked one.
    lock: Option<crate::personal::lock::blocks::BlockLog>,
    data_dir: Option<PathBuf>,
    tokens: Vec<String>,
}

impl Policy {
    /// Why the resolved file may not be sent.
    fn refuse(&self, path: &Path) -> Option<&'static str> {
        const OUTSIDE: &str = "it is outside your project and workspaces";
        const SECRET: &str = "it looks like a secret or credential file";
        const PRIVATE: &str = "it is in mahcode's private data";
        let roots: Vec<&PathBuf> = self.roots.iter().filter(|r| path.starts_with(r)).collect();
        if roots.is_empty() && !self.anywhere {
            return Some(OUTSIDE);
        }
        if let Some(data) = self.data_dir.as_deref().filter(|d| path.starts_with(d)) {
            // Only a root strictly inside the data directory (a worktree, the
            // attachments) opens a part of it.
            let opened = roots
                .iter()
                .any(|r| r.starts_with(data) && r.as_path() != data);
            if !opened
                || path.starts_with(data.join("telegram"))
                || path.starts_with(data.join(super::roles::PERSONAL_DIR))
                || path.starts_with(data.join("relay"))
            {
                return Some(PRIVATE);
            }
        }
        let dirs: Vec<String> = path
            .parent()?
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        let secret_dir = dirs.iter().any(|d| SECRET_DIRS.contains(&d.as_str()))
            || dirs
                .windows(2)
                .any(|w| w[0] == ".config" && SECRET_CONFIGS.contains(&w[1].as_str()));
        let name = path.file_name()?.to_string_lossy();
        (secret_dir || secret_name(&name)).then_some(SECRET)
    }
}

/// The switches in force for a personal bot's running turn.
fn personal_switches(state: &AppState, bot: &BotRecord) -> crate::personal::BotPermissions {
    crate::personal::policy_for(&state.db, bot.session_id)
        .map(|policy| policy.permissions)
        .unwrap_or_default()
}

/// Where a bot may take files from: resolved roots and "anywhere".
fn roots(state: &AppState, bot: &BotRecord, working: Option<PathBuf>) -> (Vec<PathBuf>, bool) {
    let project = state.db.get_project_by_id(&bot.project_id).ok().flatten();
    let project = project.map(|p| PathBuf::from(p.path));
    if bot.kind == BotKind::Personal {
        // Its folder and what its person sent, as far as its switches go.
        let permissions = personal_switches(state, bot);
        if !permissions.files {
            return (Vec::new(), false);
        }
        let mut roots = vec![state.transcript_mgr.attachments_dir(&bot.session_id)];
        roots.extend(project);
        let policy = crate::personal::policy_for(&state.db, bot.session_id);
        if policy.is_some_and(|p| p.locked() && p.bot_turn.is_none()) {
            let shared = crate::personal::access::folders::usable(state, &bot.id);
            roots.extend(shared.into_iter().map(|folder| folder.path));
        }
        return (roots, permissions.files_elsewhere);
    }
    let workspaces = state.db.list_workspaces(&bot.project_id, false, false);
    let mut roots: Vec<PathBuf> = workspaces
        .unwrap_or_default()
        .into_iter()
        .map(|w| PathBuf::from(w.path))
        .collect();
    roots.extend(project);
    roots.extend(working);
    roots.push(state.transcript_mgr.attachments_dir(&bot.session_id));
    (roots, false)
}

fn policy(state: &AppState, handle: &TelegramHandle, bot: &BotRecord) -> (Policy, PathBuf) {
    let project = state.db.get_project_by_id(&bot.project_id).ok().flatten();
    let session = state.db.get_session(&bot.session_id).ok().flatten();
    let project = project.map(|p| PathBuf::from(p.path));
    let working = session.and_then(|s| s.working_dir).map(PathBuf::from);
    let base = working.clone().or(project).unwrap_or_default();
    let (roots, anywhere) = roots(state, bot, working);
    let data_dir = {
        let shared = handle.lock();
        let files = shared.runtime.as_ref().map(|r| &r.files);
        files.and_then(|f| f.data_dir()).map(Path::to_path_buf)
    };
    let tokens = [Some(handle.clone()), handle.other()]
        .into_iter()
        .flatten()
        .filter_map(|h| h.lock().runtime.as_ref().and_then(|r| r.files.token()))
        .collect();
    let policy = Policy {
        roots: roots
            .iter()
            .filter(|r| r.is_absolute())
            .filter_map(|r| r.canonicalize().ok())
            // A root of `/` would allow everything.
            .filter(|r| r.parent().is_some())
            .collect(),
        anywhere,
        lock: (bot.kind == BotKind::Personal && personal_switches(state, bot).locked())
        .then(|| crate::personal::lock::blocks::BlockLog::new(state, &bot.id)),
        data_dir: data_dir.and_then(|d| d.canonicalize().ok()),
        tokens,
    };
    (policy, base)
}

async fn read(policy: &Policy, base: &Path, raw: &str) -> Result<Outgoing, String> {
    let refused = |why: &str| format!("cannot send `{raw}`: {why}");
    let requested = base.join(raw);
    let path = tokio::fs::canonicalize(&requested)
        .await
        .map_err(|_| refused("no such file"))?;
    // The name as asked for counts too: `.env` may be a link to `settings`.
    let asked = requested.file_name().map(|n| n.to_string_lossy());
    if asked.is_some_and(|n| secret_name(&n)) {
        return Err(refused("it looks like a secret or credential file"));
    }
    if let Some(why) = policy.refuse(&path) {
        if let Some(log) = &policy.lock {
            log.record(super::tool::NAME, &format!("{} ({why})", path.display()));
        }
        return Err(refused(why));
    }
    let checked = tokio::fs::symlink_metadata(&path)
        .await
        .map_err(|_| refused("no such file"))?;
    // Before opening: a pipe or device would block or never end.
    if !checked.is_file() {
        return Err(refused("it is not a regular file"));
    }
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| refused("it cannot be read"))?;
    let meta = file
        .metadata()
        .await
        .map_err(|_| refused("it cannot be read"))?;
    // A command of the bot could swap a folder for a link between the check
    // and the opening; the descriptor says what was really opened.
    #[cfg(target_os = "linux")]
    if policy.lock.is_some() {
        use std::os::fd::AsRawFd as _;
        let real = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()));
        if real.ok().as_deref() != Some(path.as_path()) {
            return Err(refused("it changed while being checked"));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if (meta.dev(), meta.ino()) != (checked.dev(), checked.ino()) {
            return Err(refused("it changed while being checked"));
        }
        // Another name of the same file could be a secret elsewhere.
        if meta.nlink() > 1 {
            return Err(refused("it has several hard links; send a copy"));
        }
    }
    // The same two checks; no file identity is compared here, so the opened
    // path is.
    #[cfg(windows)]
    {
        if crate::open_file::opened_path(&file).ok().as_deref() != Some(path.as_path()) {
            return Err(refused("it changed while being checked"));
        }
        if !crate::open_file::hard_links(&file).is_ok_and(|links| links == 1) {
            return Err(refused("it has several hard links; send a copy"));
        }
    }
    if meta.len() > MAX_FILE {
        return Err(refused("it is larger than 50 MB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| refused("it cannot be read"))?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(refused("it is larger than 50 MB"));
    }
    if secret_content(&bytes, &policy.tokens) {
        return Err(refused("it holds a key, token or database"));
    }
    let photo = bytes.len() as u64 <= MAX_PHOTO
        && sniff_image(&bytes).is_some_and(|(mime, _)| mime != "image/gif");
    let name = safe_name(&path.file_name().unwrap_or_default().to_string_lossy());
    Ok(Outgoing {
        name,
        path,
        bytes,
        photo,
    })
}

/// Check and read every file; one refusal sends none.
pub(super) async fn load(
    state: &AppState,
    handle: &TelegramHandle,
    bot: &BotRecord,
    paths: &[String],
) -> Result<Vec<Outgoing>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let (policy, base) = policy(state, handle, bot);
    let mut files = Vec::with_capacity(paths.len());
    for raw in paths {
        files.push(read(&policy, &base, raw).await?);
    }
    Ok(files)
}

/// In `ask` mode the user approves the files first, once.
pub(super) async fn approve(
    state: &AppState,
    bot: &BotRecord,
    files: &[Outgoing],
) -> Result<(), String> {
    let session = state
        .db
        .get_session(&bot.session_id)
        .map_err(|e| e.to_string())?
        .ok_or("the bot's session is gone")?;
    let mode = crate::routes_permissions::effective_permission_mode_for_session(state, &session);
    if mode != PermissionMode::Ask {
        return Ok(());
    }
    let list: Vec<String> = files
        .iter()
        .map(|f| format!("{} ({} KB)", f.path.display(), f.bytes.len().div_ceil(1024)))
        .collect();
    let workspace = session.working_dir.map(PathBuf::from).unwrap_or_default();
    let request = PermissionRequest {
        session_id: bot.session_id,
        prompt_session_id: bot.session_id,
        message_id: MessageId::new(),
        call_id: uuid::Uuid::new_v4().to_string(),
        workspace_root: workspace.clone(),
        tool_name: super::tool::NAME.to_string(),
        arguments: serde_json::json!({}),
        canonical_target: files[0].path.clone(),
        suggested_directory: workspace,
        // One-shot by construction: no grant can cover it.
        capability: PermissionCapability::Automation,
        protected_path: false,
        detail: Some(format!("Send to Telegram:\n{}", list.join("\n"))),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let decision = tokio::time::timeout(
        APPROVAL_TIMEOUT,
        state.permission_service.request_permission(request, cancel),
    )
    .await;
    match decision {
        Ok(Ok(PermissionDecision::AllowOnce | PermissionDecision::AllowDirectory)) => Ok(()),
        _ => Err("the user did not allow sending these files; do not retry unless asked".into()),
    }
}
