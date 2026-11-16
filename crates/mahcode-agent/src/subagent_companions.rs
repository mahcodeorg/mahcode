//! Companion tools implied by a subagent allow-list entry.
//!
//! A profile (or `tools` argument) that allows `shell` also gets the
//! background-process follow-up tools, because a promoted or `background:
//! true` shell command is unusable without them. Profiles without `shell`
//! (e.g. read-only reviewers) never gain `process_kill`. A deny-list still
//! removes any of them explicitly.

use std::collections::HashSet;

use mahcode_tools::PROCESS_TOOL_NAMES;

/// Add the process tools to an allow-list containing `shell`, when the
/// parent registry offers them.
pub(crate) fn with_shell_companions(
    mut allowed: Vec<String>,
    available: &HashSet<String>,
) -> Vec<String> {
    if allowed.iter().any(|name| name == "shell") {
        for name in PROCESS_TOOL_NAMES {
            if available.contains(name) && !allowed.iter().any(|allowed| allowed == name) {
                allowed.push(name.to_string());
            }
        }
    }
    allowed
}
