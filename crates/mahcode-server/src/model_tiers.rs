//! Model tiers: flags older/pinned model versions as `secondary` so UIs can
//! show only the top models and tuck the rest into a "More models" submenu.

use std::collections::HashMap;

use crate::routes::ModelInfo;

const CLAUDE_CODE_PREFIX: &str = "claude-code/";

/// Marks older versions within each (provider, family) group, and pinned
/// Claude Code versions, as secondary. Configured models are never secondary.
pub fn mark_secondary(models: &mut [ModelInfo]) {
    let parsed: Vec<Option<(String, String, Vec<u64>)>> = models
        .iter()
        .map(|m| {
            if m.id.starts_with(CLAUDE_CODE_PREFIX) {
                return None;
            }
            let (provider, key) = m.id.split_once('/').unwrap_or(("", m.id.as_str()));
            let (family, version) = family_and_version(strip_effort(key));
            Some((provider.to_string(), family, version))
        })
        .collect();

    let mut max_versions: HashMap<(&str, &str), &Vec<u64>> = HashMap::new();
    for (provider, family, version) in parsed.iter().flatten() {
        if version.is_empty() {
            continue;
        }
        max_versions
            .entry((provider.as_str(), family.as_str()))
            .and_modify(|max| {
                if version > *max {
                    *max = version;
                }
            })
            .or_insert(version);
    }

    for (model, parsed) in models.iter_mut().zip(&parsed) {
        model.secondary = if model.status == "configured" {
            false
        } else if let Some(rest) = model.id.strip_prefix(CLAUDE_CODE_PREFIX) {
            // The CLI treats ids not starting with `claude-` as rolling aliases.
            strip_effort(rest).starts_with("claude-")
        } else if let Some((provider, family, version)) = parsed {
            !version.is_empty()
                && max_versions
                    .get(&(provider.as_str(), family.as_str()))
                    .is_some_and(|max| version < *max)
        } else {
            false
        };
    }
}

/// Strips a reasoning-effort suffix introduced by `:` (for known effort
/// names) or `#`.
fn strip_effort(key: &str) -> &str {
    let base = key.split('#').next().unwrap_or(key);
    if let Some((prefix, suffix)) = base.rsplit_once(':')
        && mahcode_provider::model_registry::is_known_effort_suffix(suffix)
    {
        return prefix;
    }
    base
}

/// Splits a model key into its family (non-version tokens joined by `-`) and
/// version components. Long digit runs (date snapshots) are ignored.
fn family_and_version(key: &str) -> (String, Vec<u64>) {
    let mut family = Vec::new();
    let mut version = Vec::new();
    for token in key.split(['-', '.', '_', '/']).filter(|t| !t.is_empty()) {
        if token.bytes().all(|b| b.is_ascii_digit()) {
            if token.len() <= 4 {
                version.push(token.parse().unwrap_or(0));
            }
            // len 5 is neither a version nor a snapshot date; treat as noise.
            continue;
        }
        family.push(token);
    }
    (family.join("-"), version)
}

#[cfg(test)]
#[path = "model_tiers_tests.rs"]
mod tests;
