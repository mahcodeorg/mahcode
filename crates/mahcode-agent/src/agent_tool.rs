//! Searchable metadata discovery for configured agent profiles.

use std::path::{Path, PathBuf};

use glob::Pattern;
use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::agent_registry::AgentRegistry;

const MAX_LIST_RESULTS: usize = 50;
const MAX_QUERY_CHARS: usize = 128;
const MAX_PATTERN_CHARS: usize = 128;

/// Lets an agent resolve names mentioned by a user or loaded skill to actual
/// configured agent profiles. It never returns profile prompt bodies.
pub struct AgentTool {
    workspace_root: PathBuf,
    config_dir: Option<PathBuf>,
}

impl AgentTool {
    pub fn new(workspace_root: impl AsRef<Path>, config_dir: Option<PathBuf>) -> Self {
        Self {
            workspace_root: workspace_root.as_ref().to_path_buf(),
            config_dir,
        }
    }
}

#[derive(Deserialize)]
struct AgentToolArgs {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
}

impl AsyncTool for AgentTool {
    fn name(&self) -> &str {
        "agents"
    }

    fn description(&self) -> &str {
        "List or search configured agent profiles. Provide either query or pattern, never both. Query searches names and descriptions, including multi-word queries matched term by term; pattern is a glob matched only against canonical agent names. Use this before delegating to an agent named by the user or a loaded skill; pass the discovered canonical name to spawn_agent. Returns metadata only, never agent instructions."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive search over agent names and descriptions; multi-word queries match terms independently, with exact phrases, substrings, and strong term matches preferred. Do not combine with pattern."
                },
                "pattern": {
                    "type": "string",
                    "description": "Optional glob pattern matched against canonical agent names only (for example, '*review*'). Do not combine with query."
                }
            },
            "additionalProperties": false
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let args: AgentToolArgs = serde_json::from_value(params)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            if args.query.is_some() && args.pattern.is_some() {
                return Err(ToolError::InvalidArguments(
                    "provide either `query` or `pattern`, not both".to_string(),
                ));
            }
            let registry =
                AgentRegistry::discover(&self.workspace_root, self.config_dir.as_deref());
            let mut matching: Vec<_> = if let Some(pattern) = args.pattern {
                let pattern = pattern.trim();
                if pattern.is_empty() {
                    return Err(ToolError::InvalidArguments(
                        "agent glob `pattern` must not be empty".to_string(),
                    ));
                }
                if pattern.chars().count() > MAX_PATTERN_CHARS {
                    return Err(ToolError::InvalidArguments(format!(
                        "agent glob `pattern` exceeds the {MAX_PATTERN_CHARS}-character limit"
                    )));
                }
                let pattern = pattern.to_string();
                let glob = Pattern::new(&pattern).map_err(|error| {
                    ToolError::InvalidArguments(format!(
                        "invalid agent glob pattern `{pattern}`: {error}"
                    ))
                })?;
                registry
                    .list()
                    .into_iter()
                    .filter(|agent| glob.matches(&agent.name))
                    .map(|agent| (0, 0, agent))
                    .collect()
            } else {
                let query: String = args
                    .query
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase()
                    .chars()
                    .take(MAX_QUERY_CHARS)
                    .collect();
                registry
                    .list()
                    .into_iter()
                    .filter_map(|agent| {
                        agent_match_rank(&agent.name, &agent.description, &query)
                            .map(|(rank, distance)| (rank, distance, agent))
                    })
                    .collect()
            };
            matching.sort_by(|left, right| {
                left.0
                    .cmp(&right.0)
                    .then_with(|| left.1.cmp(&right.1))
                    .then_with(|| left.2.name.cmp(&right.2.name))
            });
            let total = matching.len();
            let agents: Vec<_> = matching
                .into_iter()
                .take(MAX_LIST_RESULTS)
                .map(|(_, _, agent)| {
                    json!({
                        "name": agent.name,
                        "description": agent.description,
                        "format": agent.format,
                        "path": agent.source_path,
                        "model": agent.model,
                        "mode": agent.mode,
                    })
                })
                .collect();
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: serde_json::to_string_pretty(&json!({
                    "agents": agents,
                    "total_matches": total,
                    "truncated": total > MAX_LIST_RESULTS,
                }))
                .unwrap_or_else(|_| "{\"agents\":[]}".to_string()),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

fn agent_match_rank(name: &str, description: &str, query: &str) -> Option<(u8, usize)> {
    if query.is_empty() {
        return Some((1, 0));
    }
    let name = name.to_lowercase();
    let description = description.to_lowercase();
    if name == query || description == query {
        return Some((0, 0));
    }
    if name.contains(query) || description.contains(query) {
        return Some((1, 0));
    }

    let query_terms = unique_terms(query);
    if query_terms.len() > 1 {
        let name_terms = terms(&name);
        let description_terms = terms(&description);
        let mut matched_terms = 0;
        let mut name_matches = 0;
        let mut match_cost = 0;

        for query_term in &query_terms {
            let name_cost = best_term_match(query_term, &name_terms);
            let description_cost = best_term_match(query_term, &description_terms);
            let best_cost = name_cost.into_iter().chain(description_cost).min();
            if let Some(cost) = best_cost {
                matched_terms += 1;
                match_cost += cost;
                if name_cost.is_some() {
                    name_matches += 1;
                }
            }
        }

        // Requiring two terms and at least half the query to match keeps broad
        // words such as "code review" from returning every configured agent.
        if matched_terms < 2 || matched_terms * 2 < query_terms.len() {
            return None;
        }

        let unmatched_terms = query_terms.len() - matched_terms;
        let name_penalty = usize::from(name_matches == 0) * 3;
        return Some((2, unmatched_terms * 100 + match_cost + name_penalty));
    }

    let query_chars: Vec<_> = query.chars().collect();
    let threshold = (query_chars.len() / 3).max(1);
    let best = name
        .split(|character: char| !character.is_alphanumeric())
        .chain(std::iter::once(name.as_str()))
        .chain(description.split(|character: char| !character.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(|word| levenshtein(&query_chars, &word.chars().collect::<Vec<_>>()))
        .filter(|distance| *distance <= threshold)
        .min()?;
    Some((2, best))
}

fn unique_terms(value: &str) -> Vec<String> {
    let mut output = Vec::new();
    for term in terms(value) {
        if !output.contains(&term) {
            output.push(term);
        }
    }
    output
}

fn terms(value: &str) -> Vec<String> {
    value
        .split(|character: char| !character.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Exact terms are preferred, followed by prefixes and then conservative typo
/// correction. Very short words are never fuzzily matched to avoid noise.
fn best_term_match(query: &str, candidates: &[String]) -> Option<usize> {
    let query_chars: Vec<_> = query.chars().collect();
    candidates
        .iter()
        .filter_map(|candidate| {
            if candidate == query {
                return Some(0);
            }
            let candidate_char_count = candidate.chars().count();
            if query_chars.len() >= 3
                && candidate_char_count >= 3
                && (candidate.starts_with(query) || query.starts_with(candidate))
            {
                return Some(1);
            }
            if query_chars.len() < 4 {
                return None;
            }
            let candidate_chars: Vec<_> = candidate.chars().collect();
            let threshold = if query_chars.len() >= 8 { 2 } else { 1 };
            let distance = levenshtein(&query_chars, &candidate_chars);
            (distance <= threshold).then_some(distance)
        })
        .min()
}

pub(crate) fn levenshtein(left: &[char], right: &[char]) -> usize {
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];
    for (left_index, left_char) in left.iter().enumerate() {
        current[0] = left_index + 1;
        for (right_index, right_char) in right.iter().enumerate() {
            let substitution = previous[right_index] + usize::from(left_char != right_char);
            current[right_index + 1] = (previous[right_index + 1] + 1)
                .min(current[right_index] + 1)
                .min(substitution);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

#[cfg(test)]
#[path = "agent_tool_tests.rs"]
mod tests;
