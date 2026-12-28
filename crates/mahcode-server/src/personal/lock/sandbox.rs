//! The bubblewrap sandbox a locked bot's commands run in: its folder
//! read-write, the system read-only, and nothing else of this computer.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::personal::access::Shared;

use super::git;

/// Parts of `/etc` that programs need to start. No credentials.
const ETC: [&str; 7] = [
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/alternatives",
    "/etc/localtime",
    "/etc/fonts",
    "/etc/mime.types",
];
const TMP_BYTES: &str = "1073741824";

fn bwrap() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .chain([PathBuf::from("/usr/bin")])
        .map(|dir| dir.join("bwrap"))
        .find(|path| path.is_absolute() && path.is_file())
}

/// The namespaces and limits every sandbox gets.
fn isolation() -> impl Iterator<Item = &'static str> {
    [
        "--unshare-user",
        "--unshare-ipc",
        "--unshare-pid",
        "--unshare-net",
        "--unshare-uts",
        "--unshare-cgroup-try",
        "--disable-userns",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
    ]
    .into_iter()
}

/// Why an entire locked personal bot turn must be refused on `os`.
///
/// On Windows, filesystem sandboxing is unavailable, so locked personal bots
/// must never run unlocked — even for file tools alone.
pub(crate) fn turn_refusal_for(os: &str) -> Option<&'static str> {
    if os == "windows" {
        Some("locked personal bots are not supported on Windows yet because filesystem sandboxing is unavailable")
    } else {
        None
    }
}

/// Why commands cannot be sandboxed here, given what was found.
pub(crate) fn refusal_for(os: &str, bwrap: Option<&Path>, landlock: bool) -> Option<String> {
    if os != "linux" {
        return Some("the command sandbox needs Linux".into());
    }
    let Some(bwrap) = bwrap else {
        return Some("bubblewrap (`bwrap`) is not installed".into());
    };
    if !landlock {
        return Some("this Linux kernel has no Landlock".into());
    }
    let probe = std::process::Command::new(bwrap)
        .args(isolation())
        .args(["--ro-bind", "/", "/", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match probe {
        Ok(status) if status.success() => None,
        _ => Some("bubblewrap cannot create a sandbox on this computer".into()),
    }
}

/// Why commands of a locked bot are refused on this computer; `None` when the
/// sandbox works. Checked once per daemon run.
pub(crate) fn unavailable() -> Option<&'static str> {
    static REASON: OnceLock<Option<String>> = OnceLock::new();
    REASON
        .get_or_init(|| {
            refusal_for(std::env::consts::OS, bwrap().as_deref(), super::landlock::supported())
        })
        .as_deref()
}

/// The launcher a command is appended to (`… sh -c <command>`). `shared`
/// comes parents first.
pub(crate) fn command_prefix(
    folder: &Path,
    shared: &[Shared],
) -> Result<Vec<String>, String> {
    if let Some(reason) = unavailable() {
        return Err(reason.to_string());
    }
    let launcher = bwrap().ok_or("bubblewrap is not installed")?;
    let folder = folder.canonicalize().map_err(|_| "the folder does not exist")?;
    let folder = folder.to_str().ok_or("the folder's name is not valid text")?;
    let mut args = vec![launcher.to_string_lossy().into_owned()];
    let mut add = |list: &[&str]| args.extend(list.iter().map(|a| a.to_string()));
    add(&isolation().collect::<Vec<_>>());
    add(&["--clearenv"]);
    for (name, value) in [
        ("PATH", "/usr/local/bin:/usr/bin:/bin"),
        ("HOME", folder),
        ("TMPDIR", "/tmp"),
        ("LANG", "C.UTF-8"),
        ("TERM", "dumb"),
    ] {
        add(&["--setenv", name, value]);
    }
    add(&["--ro-bind", "/usr", "/usr"]);
    for dir in ["/bin", "/sbin", "/lib", "/lib64"] {
        match std::fs::read_link(dir) {
            Ok(target) => add(&["--symlink", &target.to_string_lossy(), dir]),
            Err(_) => add(&["--ro-bind-try", dir, dir]),
        }
    }
    for path in ETC {
        add(&["--ro-bind-try", path, path]);
    }
    add(&["--proc", "/proc", "--dev", "/dev", "--size", TMP_BYTES, "--tmpfs", "/tmp"]);
    // Parents are mounted before what is inside them, so the own folder stays
    // writable inside a folder shared read-only.
    let mut mounts: Vec<(&Path, bool, bool)> =
        shared.iter().map(|s| (s.path.as_path(), s.write, true)).collect();
    mounts.push((Path::new(folder), true, false));
    mounts.sort_by_key(|(path, ..)| path.components().count());
    for (path, write, is_shared) in mounts {
        let text = path.to_str().ok_or("a shared folder's name is not valid text")?;
        add(&[if write { "--bind" } else { "--ro-bind" }, text, text]);
        if write && is_shared {
            // What the owner's own programs take orders from stays as it is.
            // Fail closed if the folder cannot be scanned completely.
            for kept in git::kept_in(path)? {
                let kept = kept.to_string_lossy();
                add(&["--ro-bind-try", &kept, &kept]);
            }
        }
    }
    add(&["--remount-ro", "/", "--chdir", folder, "--"]);
    Ok(args)
}
