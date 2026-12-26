//! In-memory permission request coordination and project-local directory grants.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_core::tool::{
    BoxFuture, PermissionCapability, PermissionDecision, PermissionGrant, PermissionRequest,
    ToolError, ToolPermissionService,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, broadcast, oneshot};
use uuid::Uuid;

/// Safe, display-only permission prompt sent to WebSocket clients.
///
/// Tool arguments are intentionally omitted: write arguments can contain full
/// file contents and secrets. The exact arguments remain in the in-memory
/// request held by the waiting tool future.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionPrompt {
    pub request_id: String,
    /// Child/foreground session that owns the exact tool call.
    pub session_id: mahcode_core::SessionId,
    /// Parent session whose active client may answer this prompt.
    pub prompt_session_id: mahcode_core::SessionId,
    pub message_id: mahcode_core::MessageId,
    pub call_id: String,
    pub tool_name: String,
    pub canonical_target: PathBuf,
    pub suggested_directory: PathBuf,
    pub capability: PermissionCapability,
    /// Full description of a non-filesystem request (automation approvals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl PermissionPrompt {
    fn from_request(request_id: String, request: &PermissionRequest) -> Self {
        Self {
            request_id,
            session_id: request.session_id,
            prompt_session_id: request.prompt_session_id,
            message_id: request.message_id,
            call_id: request.call_id.clone(),
            tool_name: request.tool_name.clone(),
            canonical_target: request.canonical_target.clone(),
            suggested_directory: request.suggested_directory.clone(),
            capability: request.capability,
            detail: request.detail.clone(),
        }
    }
}

struct PendingPermission {
    request: PermissionRequest,
    decision_tx: oneshot::Sender<PermissionDecision>,
}

#[derive(Clone)]
pub struct PermissionCoordinator {
    pending: Arc<Mutex<HashMap<String, PendingPermission>>>,
    prompt_tx: broadcast::Sender<PermissionPrompt>,
    grant_write_lock: Arc<Mutex<()>>,
    prompt_permit: Arc<Semaphore>,
    /// Where attached files are stored, one folder per session.
    attachments: Arc<std::sync::OnceLock<std::path::PathBuf>>,
    /// The latest decisions, so a late answer elsewhere can say what happened.
    decided: Arc<Mutex<VecDeque<(String, PermissionDecision)>>>,
}

/// Decisions remembered by [`PermissionCoordinator::decision_of`].
const DECIDED_LIMIT: usize = 200;

impl PermissionCoordinator {
    pub fn new() -> Self {
        let (prompt_tx, _) = broadcast::channel(64);
        Self {
            pending: Arc::default(),
            prompt_tx,
            grant_write_lock: Arc::default(),
            prompt_permit: Arc::new(Semaphore::new(1)),
            attachments: Arc::default(),
            decided: Arc::default(),
        }
    }

    /// A session may read what was attached to it without asking.
    pub(crate) fn set_attachments_root(&self, root: std::path::PathBuf) {
        let _ = self.attachments.set(root);
    }

    fn reads_own_attachment(&self, request: &PermissionRequest) -> bool {
        let Some(root) = self.attachments.get().and_then(|r| r.canonicalize().ok()) else {
            return false;
        };
        // The target is resolved, so a link leading elsewhere does not pass.
        request.capability == PermissionCapability::Read
            && [request.session_id, request.prompt_session_id]
                .iter()
                .any(|id| request.canonical_target.starts_with(root.join(id.to_string())))
    }

    /// How a request that is no longer pending was decided; `None` when it was
    /// cancelled (or decided long ago).
    pub(crate) fn decision_of(&self, request_id: &str) -> Option<PermissionDecision> {
        self.decided
            .lock()
            .expect("permission lock poisoned")
            .iter()
            .find(|(id, _)| id == request_id)
            .map(|(_, decision)| *decision)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<PermissionPrompt> {
        self.prompt_tx.subscribe()
    }

    /// Checks whether `session_id` is authorized to answer or view `request_id`
    /// (either as the prompt session or as the subagent session executing the tool).
    pub fn is_session_authorized(
        &self,
        session_id: mahcode_core::SessionId,
        request_id: &str,
    ) -> bool {
        let pending = self.pending.lock().expect("permission lock poisoned");
        if let Some(req) = pending.get(request_id) {
            req.request.prompt_session_id == session_id
                || req.request.session_id == session_id
        } else {
            false
        }
    }

    /// Returns prompts still awaiting a decision for a reconnecting client.
    pub fn pending_for_session(
        &self,
        session_id: mahcode_core::SessionId,
    ) -> Vec<PermissionPrompt> {
        let pending = self.pending.lock().expect("permission lock poisoned");
        let mut prompts = pending
            .iter()
            .filter(|(_, request)| {
                request.request.prompt_session_id == session_id
                    || request.request.session_id == session_id
            })
            .map(|(request_id, pending)| {
                PermissionPrompt::from_request(request_id.clone(), &pending.request)
            })
            .collect::<Vec<_>>();
        prompts.sort_by(|left, right| left.request_id.cmp(&right.request_id));
        prompts
    }

    /// Resolve a request only if it belongs to `session_id`. A directory grant
    /// is persisted before waking the waiting operation, so later calls see it.
    pub fn resolve(
        &self,
        session_id: mahcode_core::SessionId,
        request_id: &str,
        decision: PermissionDecision,
    ) -> Result<(), String> {
        let request = {
            let pending = self.pending.lock().expect("permission lock poisoned");
            let request = pending
                .get(request_id)
                .ok_or_else(|| "permission request is no longer pending".to_string())?;
            if request.request.prompt_session_id != session_id
                && request.request.session_id != session_id
            {
                return Err("permission request belongs to a different session".to_string());
            }
            request.request.clone()
        };

        // Automation and shell approvals are always one-shot: "allow directory"
        // from a generic client counts as allow-once and never persists a grant.
        let decision = if matches!(
            request.capability,
            PermissionCapability::Automation | PermissionCapability::Shell
        ) && decision == PermissionDecision::AllowDirectory
        {
            PermissionDecision::AllowOnce
        } else {
            decision
        };
        let grant_error = if decision == PermissionDecision::AllowDirectory {
            self.persist_grant(&request).err()
        } else {
            None
        };

        let mut pending = self.pending.lock().expect("permission lock poisoned");
        let Some(request) = pending.get(request_id) else {
            return Err("permission request was already resolved".to_string());
        };
        if request.request.prompt_session_id != session_id
            && request.request.session_id != session_id
        {
            return Err("permission request belongs to a different session".to_string());
        }
        let request = pending.remove(request_id).expect("pending request checked");
        let resolved_decision = if grant_error.is_some() {
            PermissionDecision::Deny
        } else {
            decision
        };
        {
            let mut decided = self.decided.lock().expect("permission lock poisoned");
            decided.push_back((request_id.to_string(), resolved_decision));
            while decided.len() > DECIDED_LIMIT {
                decided.pop_front();
            }
        }
        request
            .decision_tx
            .send(resolved_decision)
            .map_err(|_| "permission request is no longer waiting".to_string())?;
        if let Some(error) = grant_error {
            Err(error)
        } else {
            Ok(())
        }
    }

    fn persist_grant(&self, request: &PermissionRequest) -> Result<(), String> {
        if !request
            .canonical_target
            .starts_with(&request.suggested_directory)
        {
            return Err(
                "suggested permission directory does not contain the requested path".into(),
            );
        }
        let _write_guard = self
            .grant_write_lock
            .lock()
            .expect("permission grant lock poisoned");
        let workspace = request
            .workspace_root
            .canonicalize()
            .map_err(|error| format!("cannot resolve project directory: {error}"))?;
        let config_dir =
            permission_directory(&workspace, true)?.expect("permission directory was created");
        let path = config_dir.join("permissions.local.toml");
        validate_grant_file_path(&path, &config_dir)?;
        let mut data = read_grant_file(&path)?;
        let grant = PermissionGrant {
            canonical_directory: request.suggested_directory.clone(),
            capability: request.capability,
        };
        if request.protected_path {
            let protected_grant = PermissionGrant {
                canonical_directory: request.canonical_target.clone(),
                capability: request.capability,
            };
            if !data.protected_grants.contains(&protected_grant) {
                data.protected_grants.push(protected_grant);
                data.protected_grants.sort_by(|left, right| {
                    left.canonical_directory
                        .cmp(&right.canonical_directory)
                        .then_with(|| {
                            format!("{:?}", left.capability).cmp(&format!("{:?}", right.capability))
                        })
                });
            }
        } else if !data.grants.contains(&grant) {
            data.grants.push(grant);
            data.grants.sort_by(|left, right| {
                left.canonical_directory
                    .cmp(&right.canonical_directory)
                    .then_with(|| {
                        format!("{:?}", left.capability).cmp(&format!("{:?}", right.capability))
                    })
            });
        }
        let contents = toml::to_string_pretty(&data)
            .map_err(|error| format!("cannot encode permission grant file: {error}"))?;
        let temp = path.with_extension(format!("toml.{}.tmp", Uuid::new_v4()));
        write_private_file(&temp, contents.as_bytes())
            .map_err(|error| format!("cannot write permission grant file: {error}"))?;
        if let Err(error) = fs::rename(&temp, &path) {
            let _ = fs::remove_file(&temp);
            return Err(format!("cannot update permission grant file: {error}"));
        }
        Ok(())
    }

    fn has_grant(&self, request: &PermissionRequest) -> Result<bool, String> {
        let workspace = request
            .workspace_root
            .canonicalize()
            .map_err(|error| format!("cannot resolve project directory: {error}"))?;
        let Some(config_dir) = permission_directory(&workspace, false)? else {
            return Ok(false);
        };
        let path = config_dir.join("permissions.local.toml");
        validate_grant_file_path(&path, &config_dir)?;
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(format!("cannot read permission grant file: {error}")),
        };
        let data = toml::from_str::<PermissionGrantFile>(&contents)
            .map_err(|error| format!("invalid permission grant file: {error}"))?;
        if request.protected_path {
            Ok(data.protected_grants.iter().any(|grant| {
                grant.canonical_directory == request.canonical_target
                    && grant.capability == request.capability
            }))
        } else {
            Ok(data
                .grants
                .iter()
                .any(|grant| grant.covers(&request.canonical_target, request.capability)))
        }
    }
}

impl Default for PermissionCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolPermissionService for PermissionCoordinator {
    fn request_permission<'a>(
        &'a self,
        request: PermissionRequest,
        cancellation_flag: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        Box::pin(async move {
            if self.reads_own_attachment(&request) {
                return Ok(PermissionDecision::AllowOnce);
            }
            let prompt_permit = tokio::select! {
                permit = Arc::clone(&self.prompt_permit).acquire_owned() => permit
                    .map_err(|_| ToolError::Internal("permission prompt queue is closed".into()))?,
                () = wait_until_cancelled(Arc::clone(&cancellation_flag)) => return Err(ToolError::Cancelled),
            };
            if !matches!(
                request.capability,
                PermissionCapability::Automation | PermissionCapability::Shell
            ) {
                ensure_grant_file(&request).map_err(ToolError::Internal)?;
                if self.has_grant(&request).map_err(ToolError::Internal)? {
                    return Ok(PermissionDecision::AllowDirectory);
                }
            }

            let request_id = Uuid::new_v4().to_string();
            let prompt = PermissionPrompt::from_request(request_id.clone(), &request);
            let (decision_tx, decision_rx) = oneshot::channel();
            {
                let mut pending = self.pending.lock().expect("permission lock poisoned");
                pending.insert(
                    request_id.clone(),
                    PendingPermission {
                        request,
                        decision_tx,
                    },
                );
            }
            let _ = self.prompt_tx.send(prompt);
            let cleanup = PendingCleanup {
                request_id,
                pending: Arc::clone(&self.pending),
            };
            let _prompt_permit = prompt_permit;
            let decision = tokio::select! {
                decision = decision_rx => decision.map_err(|_| {
                    ToolError::Internal("permission request was cancelled before resolution".into())
                })?,
                () = wait_until_cancelled(cancellation_flag) => return Err(ToolError::Cancelled),
            };
            drop(cleanup);
            Ok(decision)
        })
    }
}

async fn wait_until_cancelled(cancellation_flag: Arc<AtomicBool>) {
    while !cancellation_flag.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

struct PendingCleanup {
    request_id: String,
    pending: Arc<Mutex<HashMap<String, PendingPermission>>>,
}

impl Drop for PendingCleanup {
    fn drop(&mut self) {
        self.pending
            .lock()
            .expect("permission lock poisoned")
            .remove(&self.request_id);
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PermissionGrantFile {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default = "default_protected_files")]
    protected_files: Vec<String>,
    #[serde(default)]
    protected_grants: Vec<PermissionGrant>,
    #[serde(default)]
    grants: Vec<PermissionGrant>,
}

impl Default for PermissionGrantFile {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            protected_files: default_protected_files(),
            protected_grants: Vec::new(),
            grants: Vec::new(),
        }
    }
}

fn default_schema_version() -> u32 {
    1
}

fn default_protected_files() -> Vec<String> {
    vec![".env".into()]
}

/// Create the local policy file on the first permission request. This records
/// the default `.env` protection even when the requested path is outside the
/// workspace; user decisions and directory grants are stored beside it.
fn ensure_grant_file(request: &PermissionRequest) -> Result<(), String> {
    let workspace = request
        .workspace_root
        .canonicalize()
        .map_err(|error| format!("cannot resolve project directory: {error}"))?;
    let Some(config_dir) = permission_directory(&workspace, false)? else {
        permission_directory(&workspace, true)?;
        return ensure_grant_file(request);
    };
    let path = config_dir.join("permissions.local.toml");
    validate_grant_file_path(&path, &config_dir)?;
    match read_grant_file(&path) {
        Ok(_) => Ok(()),
        Err(error) if error == "permission grant file does not exist" => {
            let contents = toml::to_string_pretty(&PermissionGrantFile::default())
                .map_err(|error| format!("cannot encode default permission file: {error}"))?;
            let temp = path.with_extension(format!("toml.{}.tmp", Uuid::new_v4()));
            write_private_file(&temp, contents.as_bytes())
                .map_err(|error| format!("cannot initialize permission grant file: {error}"))?;
            if let Err(error) = fs::rename(&temp, &path) {
                let _ = fs::remove_file(&temp);
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    return read_grant_file(&path).map(|_| ());
                }
                return Err(format!("cannot initialize permission grant file: {error}"));
            }
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn read_grant_file(path: &Path) -> Result<PermissionGrantFile, String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("permission grant file does not exist".into());
        }
        Err(error) => return Err(format!("cannot read permission grant file: {error}")),
    };
    toml::from_str::<PermissionGrantFile>(&contents)
        .map_err(|error| format!("invalid permission grant file: {error}"))
}

fn validate_grant_file_path(path: &Path, config_dir: &Path) -> Result<(), String> {
    if path.exists() {
        let resolved = path
            .canonicalize()
            .map_err(|error| format!("cannot resolve permission grant file: {error}"))?;
        if !resolved.starts_with(config_dir) {
            return Err("permission grant file resolves outside the project".into());
        }
    }
    Ok(())
}

#[cfg(unix)]
fn write_private_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Resolve the project-local permission directory and reject a `.mc` symlink
/// that would redirect grant reads or writes outside the active workspace.
fn permission_directory(workspace: &Path, create: bool) -> Result<Option<PathBuf>, String> {
    let workspace = workspace
        .canonicalize()
        .map_err(|error| format!("cannot resolve project directory: {error}"))?;
    let configured = workspace.join(".mc");
    if create {
        fs::create_dir_all(&configured)
            .map_err(|error| format!("cannot create project permission directory: {error}"))?;
    } else if !configured.exists() {
        return Ok(None);
    }
    let resolved = configured
        .canonicalize()
        .map_err(|error| format!("cannot resolve project permission directory: {error}"))?;
    if !resolved.starts_with(&workspace) {
        return Err("project permission directory resolves outside the project".into());
    }
    Ok(Some(resolved))
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}
