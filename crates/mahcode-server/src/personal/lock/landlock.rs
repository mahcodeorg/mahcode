//! Run one file tool on a thread the kernel holds to the bot's folder.
//!
//! The path check in [`super::paths`] runs before the tool opens anything, and
//! a command of the same bot could swap a symlink in between. Landlock judges
//! the file actually opened, so that race gains nothing.

use std::path::PathBuf;
use std::sync::Arc;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, ToolContext, ToolError};
use serde_json::Value;

#[cfg(target_os = "linux")]
mod sys {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::PathBuf;

    const CREATE_RULESET_VERSION: u32 = 1;
    const RULE_PATH_BENEATH: u32 = 1;

    #[repr(C)]
    struct RulesetAttr {
        handled_access_fs: u64,
    }

    #[repr(C, packed)]
    struct PathBeneathAttr {
        allowed_access: u64,
        parent_fd: i32,
    }

    /// The Landlock version of this kernel; 0 without Landlock.
    pub(super) fn abi() -> i64 {
        // SAFETY: the version query takes no attribute.
        unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<RulesetAttr>(),
                0usize,
                CREATE_RULESET_VERSION,
            )
        }
    }

    /// Execute, read a file, list a directory.
    const READ: u64 = 1 | (1 << 2) | (1 << 3);

    /// Restrict the calling thread (and threads it starts) to `folders`, each
    /// with whether it may be changed.
    pub(super) fn restrict_thread(folders: &[(PathBuf, bool)]) -> std::io::Result<()> {
        let failed = std::io::Error::last_os_error;
        let abi = abi();
        if abi < 1 {
            return Err(failed());
        }
        // Execute .. MakeSym, then Refer (2) and Truncate (3).
        let mut access: u64 = (1 << 13) - 1;
        if abi >= 2 {
            access |= 1 << 13;
        }
        if abi >= 3 {
            access |= 1 << 14;
        }
        let attr = RulesetAttr { handled_access_fs: access };
        // SAFETY: `attr` outlives the call and its size is passed.
        let fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                &attr,
                std::mem::size_of::<RulesetAttr>(),
                0u32,
            )
        };
        let fd = i32::try_from(fd).map_err(|_| failed())?;
        if fd < 0 {
            return Err(failed());
        }
        // SAFETY: a new descriptor that nothing else owns.
        let ruleset = unsafe { OwnedFd::from_raw_fd(fd) };
        for (folder, write) in folders {
            let dir = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
                .open(folder)?;
            // The folder opened must be the one that was judged.
            let opened = std::fs::read_link(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
            if opened != *folder {
                return Err(std::io::Error::other("a folder moved"));
            }
            let allowed_access = if *write { access } else { READ };
            let rule = PathBeneathAttr { allowed_access, parent_fd: dir.as_raw_fd() };
            // SAFETY: `rule` and both descriptors are valid for the call.
            if unsafe {
                libc::syscall(
                    libc::SYS_landlock_add_rule,
                    ruleset.as_raw_fd(),
                    RULE_PATH_BENEATH,
                    &rule,
                    0u32,
                )
            } != 0
            {
                return Err(failed());
            }
        }
        // SAFETY: the descriptor is valid for the calls.
        unsafe {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                || libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), 0u32) != 0
            {
                return Err(failed());
            }
        }
        Ok(())
    }
}

/// Whether the kernel can hold a thread to a folder.
pub(crate) fn supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        sys::abi() >= 1
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Run `tool` confined to `folders` (real paths, with whether they may change). Without Landlock it runs as it is: there
/// commands are refused, so nothing of the bot can swap a path meanwhile.
pub(crate) async fn execute(
    folders: Vec<(PathBuf, bool)>,
    tool: Arc<dyn AsyncTool>,
    ctx: ToolContext,
    call_id: String,
    params: Value,
) -> Result<ToolResult, ToolError> {
    #[cfg(target_os = "linux")]
    if supported() {
        let (send, receive) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("locked-file-tool".into())
            .spawn(move || {
                let run = || {
                    let internal = |e: std::io::Error| {
                        ToolError::ExecutionFailed(format!("could not confine the tool: {e}"))
                    };
                    sys::restrict_thread(&folders).map_err(internal)?;
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(internal)?;
                    runtime.block_on(tool.execute(&ctx, &call_id, params))
                };
                let _ = send.send(run());
            })
            .map_err(|e| ToolError::ExecutionFailed(format!("could not start the tool: {e}")))?;
        return receive
            .await
            .unwrap_or_else(|_| Err(ToolError::ExecutionFailed("the tool failed".into())));
    }
    let _ = folders;
    tool.execute(&ctx, &call_id, params).await
}
