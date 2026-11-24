//! Shared tool allowlist and denylist policy for native sessions.

use std::collections::HashSet;

use mahcode_core::tool::{ToolError, ToolRegistry};

/// Build a registry enforcing the applicable allowlists and denylist.
pub fn filter_registry(
    registry: &ToolRegistry,
    profile_allowed: Option<&[String]>,
    requested_allowed: Option<&[String]>,
    denied: Option<&[String]>,
) -> Result<ToolRegistry, ToolError> {
    let available: Vec<_> = registry
        .list()
        .iter()
        .map(|tool| tool.name().to_string())
        .collect();
    let allowed = effective_tool_names(&available, profile_allowed, requested_allowed, denied)?;
    let mut filtered = ToolRegistry::new();
    for name in allowed {
        if let Some(tool) = registry.get(&name) {
            filtered.register(tool);
        }
    }
    Ok(filtered)
}

fn effective_tool_names(
    available: &[String],
    profile_allowed: Option<&[String]>,
    requested_allowed: Option<&[String]>,
    denied: Option<&[String]>,
) -> Result<Vec<String>, ToolError> {
    let available_set: HashSet<_> = available.iter().cloned().collect();
    let companions =
        |names| crate::subagent_companions::with_shell_companions(names, &available_set);
    let profile_allowed =
        resolve_profile_tool_names(profile_allowed, "tools", &available_set)?.map(companions);
    let requested_allowed =
        resolve_profile_tool_names(requested_allowed, "tools argument", &available_set)?
            .map(companions);
    let denied = resolve_profile_tool_names(denied, "disallowedTools", &available_set)?;

    Ok(available
        .iter()
        .filter(|name| {
            profile_allowed
                .as_ref()
                .is_none_or(|allowed| allowed.contains(name))
                && requested_allowed
                    .as_ref()
                    .is_none_or(|allowed| allowed.contains(name))
                && !denied.as_ref().is_some_and(|denied| denied.contains(name))
        })
        .cloned()
        .collect())
}

fn resolve_profile_tool_names(
    names: Option<&[String]>,
    field: &str,
    available: &HashSet<String>,
) -> Result<Option<Vec<String>>, ToolError> {
    names
        .map(|names| {
            names
                .iter()
                .map(|raw| {
                    let name = raw.trim();
                    if available.contains(name) {
                        return Ok(name.to_string());
                    }
                    let mapped = match name.to_ascii_lowercase().as_str() {
                        "read" => "read",
                        "write" => "write",
                        "edit" => "edit",
                        "bash" | "shell" => "shell",
                        "glob" => "glob",
                        "grep" => "grep",
                        _ => {
                            return Err(ToolError::InvalidArguments(format!(
                                "unknown tool '{name}' in '{field}'; use an exact Mahcode tool ID or a supported Claude builtin (Read, Write, Edit, Bash, Glob, Grep)"
                            )));
                        }
                    };
                    if !available.contains(mapped) {
                        return Err(ToolError::InvalidArguments(format!(
                            "tool '{name}' maps to '{mapped}', but that tool is unavailable in the registry"
                        )));
                    }
                    Ok(mapped.to_string())
                })
                .collect()
        })
        .transpose()
}

#[cfg(test)]
#[path = "subagent_policy_tests.rs"]
mod policy_tests;
