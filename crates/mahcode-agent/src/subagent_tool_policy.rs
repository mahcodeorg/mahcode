//! Shared tool allowlist and denylist policy for native sessions.

use std::collections::HashSet;

use mahcode_core::tool::{ToolError, ToolRegistry};
use mahcode_core::tool_deferral::{OnDemandSettings, ToolPolicy};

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
    if let Some(settings) = registry.on_demand() {
        let restricted = profile_allowed.is_some() || requested_allowed.is_some();
        let available: HashSet<String> = available.iter().cloned().collect();
        let refused = resolve_profile_tool_names(denied, "disallowedTools", &available)?;
        filtered.set_on_demand(OnDemandSettings {
            source: settings.source.clone(),
            pinned: settings.pinned.clone(),
            policy: ToolPolicy {
                allowed: restricted.then(|| allowed.iter().cloned().collect()),
                denied: refused.unwrap_or_default().into_iter().collect(),
            },
        });
    }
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

const BUILTIN_PREFIX: &str = "mcp__local-mahcode__";

/// Keep profiles written for the retired native `automations` tool and the
/// wider `memory` tool working: each name also stands for the built-in tools
/// that replaced it. Built-in entries that are not offered to models
/// (`debug_*`, `permission_prompt`) are ignored.
fn expand_aliases(names: &[String], available: &HashSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in names {
        let name = raw.trim();
        let builtins: &[&str] = match name {
            "automations" => &[
                "list_automations", "get_automation", "create_automation", "update_automation",
                "delete_automation", "run_automation", "preview_schedule",
            ],
            "memory" => &["memory_search", "memory_remember"],
            _ => &[],
        };
        let replacements: Vec<String> = builtins
            .iter()
            .map(|tool| format!("{BUILTIN_PREFIX}{tool}"))
            .filter(|tool| available.contains(tool))
            .collect();
        let hidden = name.strip_prefix(BUILTIN_PREFIX).is_some_and(|tool| {
            tool == "permission_prompt" || tool.starts_with("debug_")
        });
        if available.contains(name) || (replacements.is_empty() && !hidden) {
            out.push(name.to_string());
        }
        out.extend(replacements);
    }
    out
}

fn resolve_profile_tool_names(
    names: Option<&[String]>,
    field: &str,
    available: &HashSet<String>,
) -> Result<Option<Vec<String>>, ToolError> {
    names
        .map(|names| {
            expand_aliases(names, available)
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
