//! Fuzzy ranking of tools by name and description.

use mahcode_core::ToolDefinition;

use crate::agent_tool::levenshtein;

/// `(server prefix, short name)`; the prefix is empty for built-in names.
pub(super) fn split_server(name: &str) -> (&str, &str) {
    name.strip_prefix("mcp__")
        .and_then(|rest| rest.find("__"))
        .map_or(("", name), |end| name.split_at("mcp__".len() + end + 2))
}

/// The server name of an `mcp__server__tool` name.
pub(super) fn server_of(name: &str) -> &str {
    split_server(name).0.trim_start_matches("mcp__").trim_end_matches("__")
}

/// The only full name whose short name is `short`.
pub(super) fn full_name<'a>(short: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut found = names.filter(|name| split_server(name).1 == short);
    let first = found.next()?;
    found.next().is_none().then(|| first.to_string())
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    levenshtein(&left, &right)
}

/// One pair of neighbouring letters swapped.
fn is_swap(left: &str, right: &str) -> bool {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let differ: Vec<usize> = (0..left.len()).filter(|&i| right.get(i) != Some(&left[i])).collect();
    left.len() == right.len()
        && matches!(differ[..], [a, b] if b == a + 1 && left[a] == right[b] && left[b] == right[a])
}

/// Allowed edits: none for short words, one from 4 characters, two from 8.
fn is_typo(term: &str, word: &str) -> bool {
    let budget = match term.chars().count() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    distance(term, word) <= budget || is_swap(term, word)
}

fn word_score(term: &str, word: &str) -> usize {
    if word == term {
        10
    } else if term.len() >= 3 && word.starts_with(term) {
        7
    } else if term.len() >= 3 && (word.contains(term) || (word.len() >= 4 && term.starts_with(word))) {
        5
    } else if is_typo(term, word) {
        4
    } else {
        0
    }
}

fn best(term: &str, words: &[String]) -> usize {
    words.iter().map(|word| word_score(term, word)).max().unwrap_or(0)
}

/// Indexes of the matching definitions, best first; ties by name.
pub(super) fn rank(query: &str, definitions: &[ToolDefinition]) -> Vec<usize> {
    const FILLER: &[&str] = &["a", "an", "the", "to", "of", "for", "in", "on", "and", "or", "tool", "tools", "mcp"];
    let terms: Vec<String> = words(query).into_iter().filter(|w| !FILLER.contains(&w.as_str())).collect();
    let mut scored: Vec<(usize, &str, usize)> = definitions
        .iter()
        .enumerate()
        .filter_map(|(index, definition)| {
            let name = words(definition.name.trim_start_matches("mcp__"));
            let description = words(&definition.description);
            let score: usize = terms
                .iter()
                .map(|term| best(term, &name) * 3 + best(term, &description))
                .sum();
            // At least a typo-level match of one word.
            (score >= 4).then_some((score, definition.name.as_str(), index))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.into_iter().map(|(_, _, index)| index).collect()
}

/// Up to three names nearest to `wanted`.
pub(super) fn closest<'a>(wanted: &str, names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let short = split_server(wanted).1.to_lowercase();
    let limit = (short.chars().count() / 2).max(2);
    let mut scored: Vec<(usize, &str)> = names
        .filter_map(|name| {
            let other = split_server(name).1.to_lowercase();
            let shared = !short.is_empty() && (other.contains(&short) || short.contains(&other));
            let far = distance(&short, &other);
            (shared || far <= limit).then_some((if shared { 0 } else { far }, name))
        })
        .collect();
    scored.sort();
    scored.into_iter().take(3).map(|(_, name)| name.to_string()).collect()
}
