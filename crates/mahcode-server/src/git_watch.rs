//! Following one file on a remote branch: fetch it into a private ref, then
//! list and read the commits that touched the file. Nothing here touches the
//! working tree, the index, `HEAD`, local branches or remote-tracking refs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::git_runner::{GitRunOptions, run_git_env, validate_repo_relative_path};

const LOCAL_TIMEOUT: Duration = Duration::from_secs(20);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_ERROR_CHARS: usize = 300;

/// A short, readable failure without credentials.
pub(crate) type WatchResult<T> = Result<T, String>;

/// One commit that touched the followed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommitInfo {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Commit time, unix seconds.
    pub time: i64,
    pub subject: String,
}

/// What one commit did to the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FileChange {
    pub added: Vec<String>,
    /// Existing lines were changed or removed.
    pub rewrote: bool,
}

struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

async fn git_full(
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    envs: &[(&str, String)],
) -> WatchResult<Output> {
    let options = GitRunOptions {
        timeout,
        max_stdout_bytes: MAX_OUTPUT,
        ..GitRunOptions::default()
    };
    let out = run_git_env(dir, args, &options, envs)
        .await
        .map_err(|error| scrub(&error.to_string()))?;
    if out.timed_out {
        return Err("git timed out".into());
    }
    Ok(Output {
        ok: out.status == Some(0),
        stdout: out.stdout_lossy().into_owned(),
        stderr: out.stderr_lossy().into_owned(),
    })
}

/// Stdout of a command that must succeed.
async fn git(dir: &Path, args: &[&str]) -> WatchResult<String> {
    let out = git_full(dir, args, LOCAL_TIMEOUT, &[]).await?;
    if out.ok {
        Ok(out.stdout)
    } else {
        Err(git_error(&out.stderr))
    }
}

/// The line of git's stderr that says what went wrong.
fn git_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let pick = lines
        .iter()
        .find(|l| l.starts_with("fatal:") || l.starts_with("error:") || l.starts_with("ssh:"))
        .or_else(|| lines.last())
        .copied()
        .unwrap_or("git failed");
    // ssh says why; git only says that it could not read.
    let ssh = lines
        .iter()
        .find(|l| l.contains("Permission denied") || l.starts_with("ssh:"));
    let line = ssh.copied().unwrap_or(pick);
    let line = line
        .strip_prefix("fatal: ")
        .or_else(|| line.strip_prefix("error: "))
        .unwrap_or(line);
    scrub(line)
}

/// Remove credentials from every URL in `text` and cap its length.
pub(crate) fn scrub(text: &str) -> String {
    let words: Vec<String> = text.split_whitespace().map(scrub_word).collect();
    let mut out = words.join(" ");
    if out.chars().count() > MAX_ERROR_CHARS {
        out = out.chars().take(MAX_ERROR_CHARS).collect::<String>() + "…";
    }
    out
}

fn scrub_word(word: &str) -> String {
    let Some(start) = word.find("://") else {
        return word.to_string();
    };
    let (scheme, rest) = word.split_at(start + 3);
    // Keep the quote or punctuation git puts around a URL.
    let end = rest.find(['\'', '"']).unwrap_or(rest.len());
    let (url, tail) = rest.split_at(end);
    let url = url.split(['?', '#']).next().unwrap_or_default();
    // Everything up to the last `@` is user info, whatever it contains.
    let url = url.rsplit_once('@').map_or(url, |(_, host)| host);
    format!("{scheme}{url}{tail}")
}

/// The top of the work tree that holds `dir`.
pub(crate) async fn repo_root(dir: &Path) -> WatchResult<PathBuf> {
    if !dir.is_dir() {
        return Err("the project folder does not exist".into());
    }
    let out = git(dir, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|_| "the project folder is not a Git repository".to_string())?;
    Ok(PathBuf::from(out.trim_end_matches(['\n', '\r'])))
}

/// `git config user.email` as it applies in `dir`.
pub(crate) async fn user_email(dir: &Path) -> Option<String> {
    let email = git(dir, &["config", "--get", "user.email"]).await.ok()?;
    let email = email.trim();
    (!email.is_empty()).then(|| email.to_string())
}

async fn remotes(root: &Path) -> WatchResult<Vec<String>> {
    Ok(git(root, &["remote"])
        .await?
        .lines()
        .map(str::to_string)
        .collect())
}

fn default_remote(remotes: &[String]) -> WatchResult<&str> {
    match remotes {
        [] => Err("the repository has no remote".into()),
        [only] => Ok(only),
        many => many
            .iter()
            .find(|r| *r == "origin")
            .map(String::as_str)
            .ok_or_else(|| {
                "several remotes and none is `origin`; set the branch as remote/branch".into()
            }),
    }
}

fn valid_remote_name(name: &str) -> bool {
    !name.starts_with('-')
        && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "._-/".contains(c))
}

async fn valid_branch_name(root: &Path, branch: &str) -> bool {
    !branch.starts_with('-')
        && !branch.starts_with('+')
        && !branch.chars().any(|c| c.is_control() || c.is_whitespace())
        && git(root, &["check-ref-format", &format!("refs/heads/{branch}")])
            .await
            .is_ok()
}

/// Turn `spec` (`branch`, `remote/branch` or nothing) into a remote and a
/// branch. Nothing means the remote's default branch.
pub(crate) async fn resolve_branch(
    root: &Path,
    spec: Option<&str>,
) -> WatchResult<(String, String)> {
    let remotes = remotes(root).await?;
    let spec = spec.map(str::trim).filter(|s| !s.is_empty());
    let (remote, branch) = match spec {
        Some(spec) => {
            let named = remotes.iter().find_map(|r| {
                let rest = spec.strip_prefix(r.as_str())?.strip_prefix('/')?;
                Some((r.clone(), rest.to_string()))
            });
            match named {
                Some(pair) => pair,
                None => (default_remote(&remotes)?.to_string(), spec.to_string()),
            }
        }
        None => {
            let remote = default_remote(&remotes)?.to_string();
            let branch = remote_head(root, &remote).await?;
            (remote, branch)
        }
    };
    if !valid_remote_name(&remote) {
        return Err("invalid remote name".into());
    }
    if !valid_branch_name(root, &branch).await {
        return Err("invalid branch name".into());
    }
    Ok((remote, branch))
}

/// The branch the remote's `HEAD` points at: known locally after a clone,
/// otherwise asked.
async fn remote_head(root: &Path, remote: &str) -> WatchResult<String> {
    if !valid_remote_name(remote) {
        return Err("invalid remote name".into());
    }
    let local = format!("refs/remotes/{remote}/HEAD");
    if let Ok(target) = git(root, &["symbolic-ref", "--quiet", &local]).await
        && let Some(branch) = target
            .trim()
            .strip_prefix(&format!("refs/remotes/{remote}/"))
    {
        return Ok(branch.to_string());
    }
    let out = git_network(root, &["ls-remote", "--symref", remote, "HEAD"]).await?;
    out.lines()
        .find_map(|l| {
            l.strip_prefix("ref: refs/heads/")?
                .split_whitespace()
                .next()
        })
        .map(str::to_string)
        .ok_or_else(|| "cannot tell the remote's default branch; set the branch".into())
}

/// Run a command that talks to a remote, never prompting for anything.
async fn git_network(root: &Path, args: &[&str]) -> WatchResult<String> {
    let ssh = match std::env::var("GIT_SSH_COMMAND") {
        Ok(command) if !command.trim().is_empty() => command,
        _ => match git(root, &["config", "--get", "core.sshCommand"]).await {
            Ok(command) if !command.trim().is_empty() => command.trim().to_string(),
            _ => std::env::var("GIT_SSH")
                .ok()
                .filter(|s| !s.is_empty())
                .map_or_else(
                    || "ssh".into(),
                    |p| format!("'{}'", p.replace('\'', "'\\''")),
                ),
        },
    };
    let envs = [
        (
            "GIT_SSH_COMMAND",
            format!(
                "{ssh} -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=10 -o ServerAliveCountMax=3"
            ),
        ),
        ("GIT_ASKPASS", "true".to_string()),
        ("SSH_ASKPASS_REQUIRE", "never".to_string()),
        ("GCM_INTERACTIVE", "never".to_string()),
    ];
    let out = git_full(root, args, NETWORK_TIMEOUT, &envs).await?;
    if out.ok {
        Ok(out.stdout)
    } else {
        Err(git_error(&out.stderr))
    }
}

fn private_ref(remote: &str, branch: &str) -> String {
    format!("refs/mahcode/watch/{remote}/{branch}")
}

type FetchSlot = Arc<tokio::sync::Mutex<Option<(Instant, WatchResult<String>)>>>;

/// Repository, remote and branch.
type FetchKey = (PathBuf, String, String);

static FETCHES: LazyLock<Mutex<HashMap<FetchKey, FetchSlot>>> = LazyLock::new(Mutex::default);

/// The tip of `remote`'s `branch`. Callers that pass the same `since` share
/// one fetch per repository and branch.
pub(crate) async fn fetch(
    root: &Path,
    remote: &str,
    branch: &str,
    since: Instant,
) -> WatchResult<String> {
    let slot = FETCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry((root.to_path_buf(), remote.to_string(), branch.to_string()))
        .or_default()
        .clone();
    let mut last = slot.lock().await;
    if let Some((started, result)) = last.as_ref()
        && *started >= since
    {
        return result.clone();
    }
    let started = Instant::now();
    let result = fetch_now(root, remote, branch).await;
    *last = Some((started, result.clone()));
    result
}

async fn fetch_now(root: &Path, remote: &str, branch: &str) -> WatchResult<String> {
    if !remotes(root).await?.iter().any(|r| r == remote) {
        return Err(format!("the repository has no remote `{remote}`"));
    }
    let target = private_ref(remote, branch);
    let refspec = format!("+refs/heads/{branch}:{target}");
    git_network(
        root,
        &[
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            // Leave the user's remote-tracking refs as they are.
            "--refmap=",
            "--end-of-options",
            remote,
            &refspec,
        ],
    )
    .await?;
    tip(root, remote, branch)
        .await
        .ok_or_else(|| format!("{remote}/{branch} was not found"))
}

/// The tip as of the last fetch.
pub(crate) async fn tip(root: &Path, remote: &str, branch: &str) -> Option<String> {
    let spec = format!("{}^{{commit}}", private_ref(remote, branch));
    let sha = git(root, &["rev-parse", "--verify", "--quiet", &spec])
        .await
        .ok()?;
    Some(sha.trim().to_string())
}

/// A repo-relative file path that is safe to hand to git.
pub(crate) fn clean_path(path: &str) -> WatchResult<String> {
    let mut path = path.trim();
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    let bad = path.starts_with('-')
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".git");
    if bad || validate_repo_relative_path(path).is_err() {
        return Err(
            "the file must be a path inside the repository, such as docs/MAILBOX.md".into(),
        );
    }
    Ok(path.to_string())
}

/// Whether `path` is a regular file in `rev`.
pub(crate) async fn is_file(root: &Path, rev: &str, path: &str) -> WatchResult<bool> {
    let out = git(root, &["ls-tree", "-z", "--full-tree", rev, "--", path]).await?;
    Ok(out.split('\0').any(|entry| {
        entry
            .split_once('\t')
            .is_some_and(|(meta, name)| name == path && (meta.starts_with("100")))
    }))
}

/// Whether `old` still exists and `new` descends from it.
pub(crate) async fn is_ancestor(root: &Path, old: &str, new: &str) -> WatchResult<bool> {
    let out = git_full(
        root,
        &["merge-base", "--is-ancestor", old, new],
        LOCAL_TIMEOUT,
        &[],
    )
    .await?;
    Ok(out.ok)
}

/// Commits in `from..to` that touched `path`, oldest first. Merges are listed
/// only when their result differs from every parent.
pub(crate) async fn commits_touching(
    root: &Path,
    from: &str,
    to: &str,
    path: &str,
) -> WatchResult<Vec<CommitInfo>> {
    let range = format!("{from}..{to}");
    let out = git(
        root,
        &[
            "log",
            "--topo-order",
            "--reverse",
            "--no-show-signature",
            "-z",
            "--format=%H%x00%P%x00%an%x00%ae%x00%ct%x00%s",
            &range,
            "--",
            path,
        ],
    )
    .await?;
    let fields: Vec<&str> = out.split('\0').collect();
    Ok(fields
        .chunks_exact(6)
        .map(|f| CommitInfo {
            sha: f[0].to_string(),
            parents: f[1].split_whitespace().map(str::to_string).collect(),
            author: f[2].to_string(),
            email: f[3].to_string(),
            time: f[4].parse().unwrap_or_default(),
            subject: f[5].to_string(),
        })
        .collect())
}

/// The lines `commit` added to `path`. For a merge: the lines that no parent
/// had, so conflict resolution is reported and merged entries are not repeated.
pub(crate) async fn file_change(
    root: &Path,
    commit: &CommitInfo,
    path: &str,
) -> WatchResult<FileChange> {
    if commit.parents.len() > 1 {
        return merge_change(root, commit, path).await;
    }
    let out = git(
        root,
        &[
            "show",
            "--format=",
            "--no-show-signature",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--text",
            "-U0",
            &commit.sha,
            "--",
            path,
        ],
    )
    .await?;
    Ok(parse_diff(&out))
}

pub(crate) fn parse_diff(diff: &str) -> FileChange {
    let mut change = FileChange::default();
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    let mut in_hunk = false;
    for line in diff.split('\n') {
        if line.starts_with("@@") {
            settle_hunk(&mut change, &mut added, &mut removed);
            in_hunk = true;
        } else if in_hunk && let Some(text) = line.strip_prefix('+') {
            added.push(text.to_string());
        } else if in_hunk && let Some(text) = line.strip_prefix('-') {
            removed.push(text.to_string());
        }
    }
    settle_hunk(&mut change, &mut added, &mut removed);
    change
}

/// A line both removed and added in one hunk did not change (git does this
/// when text is appended to a file without a final newline).
fn settle_hunk(change: &mut FileChange, added: &mut Vec<String>, removed: &mut Vec<String>) {
    for line in removed.drain(..) {
        match added.iter().position(|a| *a == line) {
            Some(at) => drop(added.remove(at)),
            None => change.rewrote = true,
        }
    }
    change.added.append(added);
}

async fn merge_change(root: &Path, commit: &CommitInfo, path: &str) -> WatchResult<FileChange> {
    let read = async |rev: &str| -> String {
        git(root, &["cat-file", "blob", &format!("{rev}:{path}")])
            .await
            .unwrap_or_default()
    };
    let merged = read(&commit.sha).await;
    let mut parents = Vec::new();
    for parent in &commit.parents {
        parents.push(read(parent).await);
    }
    let count = |text: &str| {
        let mut lines: HashMap<String, usize> = HashMap::new();
        for line in text.lines() {
            *lines.entry(line.to_string()).or_default() += 1;
        }
        lines
    };
    let merged_count = count(&merged);
    let parent_counts: Vec<_> = parents.iter().map(|p| count(p)).collect();
    // What some parent had is not new.
    let mut known: HashMap<&str, usize> = HashMap::new();
    for counts in &parent_counts {
        for (line, n) in counts {
            let most = known.entry(line).or_default();
            *most = (*most).max(*n);
        }
    }
    let mut added = Vec::new();
    for line in merged.lines() {
        match known.get_mut(line) {
            Some(n) if *n > 0 => *n -= 1,
            _ => added.push(line.to_string()),
        }
    }
    let rewrote = parent_counts.first().is_some_and(|first| {
        first.iter().any(|(line, n)| {
            let everywhere = parent_counts
                .iter()
                .map(|p| p.get(line).copied().unwrap_or(0))
                .fold(*n, usize::min);
            merged_count.get(line).copied().unwrap_or(0) < everywhere
        })
    });
    Ok(FileChange { added, rewrote })
}

/// The tracked file called `name` closest to the top of `dir`, as a
/// repo-relative path.
pub(crate) async fn find_tracked(dir: &Path, name: &str) -> Option<String> {
    let out = git(dir, &["ls-files", "-z", "--full-name"]).await.ok()?;
    out.split('\0')
        .filter(|p| p.rsplit('/').next() == Some(name))
        .min_by_key(|p| (p.matches('/').count(), p.len()))
        .map(str::to_string)
}
