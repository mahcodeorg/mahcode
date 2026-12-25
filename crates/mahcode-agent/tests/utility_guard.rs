//! Utility model calls must go through `mahcode_agent::utility`, so they retry,
//! time out and stop like every other one. Only the session runner and that
//! module may stream from a provider directly.

use std::path::Path;

const ALLOWED: [&str; 4] = [
    // A wrapper that passes the runner's own call on to the provider.
    "mahcode-server/src/personal/lock/attach.rs",
    "mahcode-agent/src/runner.rs",
    "mahcode-agent/src/utility.rs",
    "mahcode-agent/src/summary_request.rs",
];

const BYPASSES: [&str; 4] = [
    "provider.stream(",
    "provider.as_ref().stream(",
    ".stream(&request",
    ".stream(&req)",
];

fn scan(dir: &Path, patterns: &[&str], allowed: &[&str], found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("source dir") {
        let path = entry.expect("source entry").path();
        let name = path.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            if !name.ends_with("/tests") {
                scan(&path, patterns, allowed, found);
            }
            continue;
        }
        if !name.ends_with(".rs") || name.ends_with("tests.rs") {
            continue;
        }
        if allowed.iter().any(|allowed| name.ends_with(allowed)) {
            continue;
        }
        let code: String = std::fs::read_to_string(&path)
            .expect("readable source")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(str::split_whitespace)
            .collect();
        if patterns.iter().any(|pattern| code.contains(pattern)) {
            found.push(name);
        }
    }
}

#[test]
fn only_the_runner_and_the_utility_module_stream_from_a_provider() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(crates).expect("crates dir") {
        let path = entry.expect("crate entry").path();
        // The provider crate implements `stream`.
        if !path.ends_with("mahcode-provider") && path.join("src").is_dir() {
            scan(&path.join("src"), &BYPASSES, &ALLOWED, &mut found);
        }
    }
    assert!(
        found.is_empty(),
        "use mahcode_agent::utility::UtilityCall instead of streaming directly: {found:?}"
    );
}

/// A queue of its own would escape the daemon's limit.
#[test]
fn only_the_utility_module_makes_or_picks_a_queue() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(crates).expect("crates dir") {
        let path = entry.expect("crate entry").path().join("src");
        if path.is_dir() {
            scan(
                &path,
                &["UtilityQueue::new(", ".in_queue("],
                &["mahcode-agent/src/utility.rs", "mahcode-agent/src/utility_queue.rs"],
                &mut found,
            );
        }
    }
    // The server's one `.in_queue` names the process queue.
    found.retain(|name| !name.ends_with("mahcode-server/src/utility_model.rs"));
    assert!(found.is_empty(), "leave the call in the process queue: {found:?}");
}
